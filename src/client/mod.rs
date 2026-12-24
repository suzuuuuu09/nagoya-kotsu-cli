pub mod cache;
use crate::{cli::Cli, error::Error};
use cache::{Cache, Record};
use reqwest::header::{
    AUTHORIZATION, CACHE_CONTROL, CONTENT_TYPE, ETAG, IF_MODIFIED_SINCE, IF_NONE_MATCH,
    LAST_MODIFIED, LOCATION, REFERER,
};
use reqwest::{Request, Response, StatusCode, Url};
use serde::de::DeserializeOwned;
use std::{borrow::Cow, collections::BTreeMap, error::Error as _, sync::Arc, time::Duration};
use tokio::sync::{Mutex, OnceCell, Semaphore};
use tokio::time::Instant;

#[derive(Debug, Clone, Copy)]
pub enum Policy {
    Live,
    Master,
    Timetable,
}
impl Policy {
    fn ttl(self) -> i64 {
        match self {
            Self::Live => 0,
            Self::Master => 86400,
            Self::Timetable => 21600,
        }
    }
}
#[derive(Debug, Clone, Copy)]
pub enum Format {
    Json,
    Xml,
    Script,
}
type SharedFetch = Arc<OnceCell<Result<Arc<Record>, Error>>>;

#[derive(Clone)]
pub struct ApiClient {
    inner: Arc<Inner>,
}
struct Inner {
    client: reqwest::Client,
    timeout: Duration,
    cache: Cache,
    refresh: bool,
    verbose: bool,
    requests: Semaphore,
    memory: Mutex<BTreeMap<String, SharedFetch>>,
    raw: Mutex<BTreeMap<String, String>>,
    base: Option<String>,
}

#[derive(Debug, thiserror::Error)]
enum RequestError {
    #[error(transparent)]
    Transport(reqwest::Error),
    #[error("プロキシが接続時の認証を拒否しました (CONNECT 407)")]
    ProxyAuthenticationRequired,
    #[error("{0}")]
    Redirect(&'static str),
    #[error("HTTPタイムアウト")]
    Timeout,
}

impl RequestError {
    fn is_retryable(&self) -> bool {
        match self {
            Self::Transport(error) => error.is_connect() || error.is_timeout(),
            Self::ProxyAuthenticationRequired | Self::Redirect(_) => false,
            Self::Timeout => true,
        }
    }
}

impl From<reqwest::Error> for RequestError {
    fn from(mut error: reqwest::Error) -> Self {
        if error.is_connect() {
            let mut cause = error.source();
            while let Some(current) = cause {
                // hyper-util does not publicly expose the CONNECT error type.
                if current.to_string() == "tunnel error: proxy authorization required" {
                    return Self::ProxyAuthenticationRequired;
                }
                cause = current.source();
            }
        }
        if let Some(url) = error.url_mut() {
            strip_userinfo(url);
        }
        Self::Transport(error)
    }
}

impl ApiClient {
    pub fn new(cli: &Cli) -> Result<Self, Error> {
        let client = Self::client_builder()
            .build()
            .map_err(|e| Error::Network(e.to_string()))?;
        Ok(Self::with_client(cli, client))
    }

    fn client_builder() -> reqwest::ClientBuilder {
        reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .user_agent(concat!("nkotsu/", env!("CARGO_PKG_VERSION")))
    }

    fn with_client(cli: &Cli, client: reqwest::Client) -> Self {
        Self {
            inner: Arc::new(Inner {
                client,
                timeout: Duration::from_secs(cli.timeout),
                cache: Cache::new(cli.no_cache),
                refresh: cli.refresh,
                verbose: cli.verbose,
                requests: Semaphore::new(4),
                memory: Mutex::new(BTreeMap::new()),
                raw: Mutex::new(BTreeMap::new()),
                base: std::env::var("NKOTSU_BASE_URL").ok(),
            }),
        }
    }
    /// 通信せずに、公式サイトのパスごとに決めた応答だけを返す。
    #[cfg(test)]
    pub fn with_site_responses(cli: &Cli, responses: &[(&str, &str)]) -> Self {
        let client = Self::new(cli).unwrap();
        let mut memory = BTreeMap::new();
        for (path, body) in responses {
            let url = client.site(path);
            let record = Record {
                url: url.clone(),
                body: (*body).into(),
                content_type: String::new(),
                etag: None,
                last_modified: None,
                stored_at: 0,
                expires_at: 0,
                cache_control: String::new(),
            };
            memory.insert(
                url,
                Arc::new(OnceCell::new_with(Some(Ok(Arc::new(record))))),
            );
        }

        let mut inner = Arc::into_inner(client.inner).unwrap();
        inner.memory = Mutex::new(memory);
        inner.requests = Semaphore::new(0);
        Self {
            inner: Arc::new(inner),
        }
    }
    pub fn site(&self, path: &str) -> String {
        format!(
            "{}{}",
            self.inner
                .base
                .as_deref()
                .unwrap_or("https://www.kotsu.city.nagoya.jp")
                .trim_end_matches('/'),
            path
        )
    }
    pub fn map(&self, path: &str) -> String {
        format!(
            "{}{}",
            self.inner
                .base
                .as_deref()
                .unwrap_or("https://map.kotsu.city.nagoya.jp")
                .trim_end_matches('/'),
            path
        )
    }
    pub async fn raw(&self) -> BTreeMap<String, String> {
        self.inner.raw.lock().await.clone()
    }
    pub async fn json<T: DeserializeOwned + Default>(
        &self,
        url: String,
        policy: Policy,
    ) -> Result<T, Error> {
        let record = self.get(url, policy, Format::Json).await?;
        serde_json::from_str::<Option<T>>(record.body.trim_start_matches('\u{feff}'))
            .map(|v| v.unwrap_or_default())
            .map_err(|e| Error::Parse(e.to_string()))
    }
    pub async fn get(
        &self,
        url: String,
        policy: Policy,
        format: Format,
    ) -> Result<Arc<Record>, Error> {
        let cell = self
            .inner
            .memory
            .lock()
            .await
            .entry(url.clone())
            .or_default()
            .clone();
        cell.get_or_init(|| self.fetch(&url, policy, format))
            .await
            .clone()
    }

    async fn send_get(&self, mut request: Request) -> Result<Response, RequestError> {
        let mut redirects_left = 10;
        let started = Instant::now();
        let mut url = request.url().clone();
        let mut referer = None;
        loop {
            let remaining = self.inner.timeout.saturating_sub(started.elapsed());
            if remaining.is_zero() {
                return Err(RequestError::Timeout);
            }
            // A fresh GET lets reqwest select the proxy and its credentials for this URL.
            let mut hop = request
                .try_clone()
                .expect("GET without a body is cloneable");
            *hop.url_mut() = url;
            *hop.timeout_mut() = Some(remaining);
            if let Some(value) = referer.take() {
                hop.headers_mut().insert(REFERER, value);
            }
            let response = self.inner.client.execute(hop).await?;
            let current = response.url();
            let Some(mut next) = redirect_target(&response) else {
                return Ok(response);
            };
            if redirects_left == 0 {
                return Err(RequestError::Redirect("リダイレクト回数超過"));
            }
            redirects_left -= 1;
            if !matches!(next.scheme(), "http" | "https") {
                return Err(RequestError::Redirect(
                    "リダイレクト先のURLスキームが不正です",
                ));
            }
            if current.origin() != next.origin() {
                request.headers_mut().remove(AUTHORIZATION);
            }
            strip_userinfo(&mut next);
            if current.scheme() != "https" || next.scheme() != "http" {
                let mut value = current.clone();
                strip_userinfo(&mut value);
                value.set_fragment(None);
                referer = value.as_str().parse().ok();
            }
            url = next;
        }
    }

    async fn fetch(&self, url: &str, policy: Policy, format: Format) -> Result<Arc<Record>, Error> {
        let output_url = url_for_output(url);
        let cached = if matches!(policy, Policy::Live) {
            None
        } else {
            self.inner.cache.read(url)?
        };
        let now = chrono::Utc::now().timestamp();
        if let Some(record) = &cached
            && !self.inner.refresh
            && record.expires_at > now
        {
            validate(record, format)?;
            self.inner
                .raw
                .lock()
                .await
                .insert(output_url.into_owned(), record.body.clone());
            return Ok(Arc::new(record.clone()));
        }
        let _permit = self
            .inner
            .requests
            .acquire()
            .await
            .map_err(|e| Error::Network(e.to_string()))?;
        for attempt in 0..3 {
            let mut request = self.inner.client.get(url);
            if let Some(record) = &cached {
                if let Some(etag) = &record.etag {
                    request = request.header(IF_NONE_MATCH, etag);
                }
                if let Some(date) = &record.last_modified {
                    request = request.header(IF_MODIFIED_SINCE, date);
                }
            }
            let request = request
                .build()
                .map_err(|e| Error::Network(RequestError::from(e).to_string()))?;
            if self.inner.verbose {
                eprintln!("GET {output_url} (試行 {})", attempt + 1);
            }
            let response = match self.send_get(request).await {
                Ok(r) => r,
                Err(e) if attempt < 2 && e.is_retryable() => {
                    tokio::time::sleep(Duration::from_millis(100 * (attempt + 1))).await;
                    continue;
                }
                Err(e) => return Err(Error::Network(e.to_string())),
            };
            let status = response.status();
            if matches!(status.as_u16(), 502..=504) && attempt < 2 {
                tokio::time::sleep(Duration::from_millis(100 * (attempt + 1))).await;
                continue;
            }
            let headers = response.headers().clone();
            let header = |key| {
                headers
                    .get(key)
                    .and_then(|v| v.to_str().ok())
                    .map(str::to_owned)
            };
            let mut record = if status.as_u16() == 304 {
                cached
                    .clone()
                    .ok_or_else(|| Error::InvalidResponse("キャッシュなしの304".into()))?
            } else {
                if !status.is_success() {
                    let error = Error::Http {
                        status: status.as_u16(),
                        url: url_for_output(response.url().as_str()).into_owned(),
                    };
                    // A proxy may include authentication details in its 407 response body.
                    if status != StatusCode::PROXY_AUTHENTICATION_REQUIRED
                        && let Ok(bytes) = response.bytes().await
                        && let Ok(body) = String::from_utf8(bytes.to_vec())
                    {
                        self.inner
                            .raw
                            .lock()
                            .await
                            .insert(output_url.into_owned(), body);
                    }
                    return Err(error);
                }
                let bytes = match response.bytes().await {
                    Ok(b) => b,
                    Err(e) if attempt < 2 && (e.is_connect() || e.is_timeout()) => {
                        tokio::time::sleep(Duration::from_millis(100 * (attempt + 1))).await;
                        continue;
                    }
                    Err(e) => return Err(Error::Network(RequestError::from(e).to_string())),
                };
                let body =
                    String::from_utf8(bytes.to_vec()).map_err(|e| Error::Parse(e.to_string()))?;
                self.inner
                    .raw
                    .lock()
                    .await
                    .insert(output_url.to_string(), body.clone());
                Record {
                    url: url.into(),
                    body,
                    content_type: header(CONTENT_TYPE).unwrap_or_default(),
                    etag: None,
                    last_modified: None,
                    stored_at: now,
                    expires_at: now,
                    cache_control: String::new(),
                }
            };
            if let Some(v) = header(ETAG) {
                record.etag = Some(v);
            }
            if let Some(v) = header(LAST_MODIFIED) {
                record.last_modified = Some(v);
            }
            if let Some(v) = header(CACHE_CONTROL) {
                record.cache_control = v;
            }
            let directives: Vec<_> = record.cache_control.split(',').map(str::trim).collect();
            let ttl = if directives
                .iter()
                .any(|s| s.eq_ignore_ascii_case("no-cache"))
            {
                0
            } else {
                directives
                    .iter()
                    .find_map(|s| {
                        s.to_ascii_lowercase()
                            .strip_prefix("max-age=")
                            .and_then(|n| n.trim_matches('"').parse::<i64>().ok())
                    })
                    .unwrap_or(policy.ttl())
                    .max(0)
            };
            let age = header(reqwest::header::AGE)
                .and_then(|s| s.parse::<i64>().ok())
                .unwrap_or(0)
                .max(0);
            record.stored_at = now;
            record.expires_at = now.saturating_add(ttl.saturating_sub(age).max(0));
            validate(&record, format)?;
            if !matches!(policy, Policy::Live) {
                self.inner.cache.write(&record)?;
            }
            self.inner
                .raw
                .lock()
                .await
                .insert(output_url.into_owned(), record.body.clone());
            return Ok(Arc::new(record));
        }
        Err(Error::Network("再試行回数超過".into()))
    }
}

#[cfg(test)]
mod tests;

fn strip_userinfo(url: &mut Url) {
    let _ = url.set_username("");
    let _ = url.set_password(None);
}

fn url_for_output(url: &str) -> Cow<'_, str> {
    if let Ok(mut parsed) = Url::parse(url)
        && (!parsed.username().is_empty() || parsed.password().is_some())
    {
        strip_userinfo(&mut parsed);
        return Cow::Owned(parsed.into());
    }
    Cow::Borrowed(url)
}

fn redirect_target(response: &Response) -> Option<Url> {
    if !matches!(
        response.status(),
        StatusCode::MOVED_PERMANENTLY
            | StatusCode::FOUND
            | StatusCode::SEE_OTHER
            | StatusCode::TEMPORARY_REDIRECT
            | StatusCode::PERMANENT_REDIRECT
    ) {
        return None;
    }
    let location = std::str::from_utf8(response.headers().get(LOCATION)?.as_bytes()).ok()?;
    response.url().join(location).ok()
}

fn validate(record: &Record, format: Format) -> Result<(), Error> {
    let mime = record
        .content_type
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    let body = record.body.trim_start_matches('\u{feff}').trim_start();
    let accepted = match format {
        Format::Json => mime == "application/json" || mime.ends_with("+json"),
        Format::Xml => mime == "text/xml" || mime == "application/xml" || mime.ends_with("+xml"),
        Format::Script => matches!(
            mime.as_str(),
            "text/javascript"
                | "application/javascript"
                | "application/x-javascript"
                | "text/plain"
        ),
    };
    if !accepted
        || body.is_empty()
        || body.to_ascii_lowercase().starts_with("<!doctype html")
        || body.to_ascii_lowercase().starts_with("<html")
    {
        return Err(Error::InvalidResponse(format!(
            "{}: Content-Type {}",
            url_for_output(&record.url),
            record.content_type
        )));
    }
    if matches!(format, Format::Json) {
        serde_json::from_str::<Box<serde_json::value::RawValue>>(body)
            .map_err(|e| Error::Parse(e.to_string()))?;
    }
    Ok(())
}
