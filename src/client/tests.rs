use super::{ApiClient, Policy};
use crate::cli::Cli;
use clap::Parser;
use std::{sync::Arc, time::Duration};
use tokio::{
    io::{AsyncBufReadExt, AsyncRead, AsyncWriteExt, BufReader, copy_bidirectional},
    net::{TcpListener, TcpStream},
    time::timeout,
};
use tokio_rustls::{
    TlsAcceptor,
    rustls::{ServerConfig, pki_types::PrivatePkcs8KeyDer},
};

async fn request_headers(stream: &mut (impl AsyncRead + Unpin)) -> String {
    let mut reader = BufReader::new(stream);
    let mut headers = String::new();
    loop {
        let mut line = String::new();
        assert_ne!(reader.read_line(&mut line).await.unwrap(), 0);
        if line == "\r\n" {
            return headers;
        }
        headers.push_str(&line);
    }
}

#[tokio::test]
async fn authenticated_connect_fetches_https_without_forwarding_proxy_credentials() {
    const AUTHORIZATION: &str = "proxy-authorization: Basic bmtvdHN1LXVzZXI6cHJveHktc2VjcmV0";
    let origin = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let proxy = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin_addr = origin.local_addr().unwrap();
    let proxy_addr = proxy.local_addr().unwrap();

    // These certificates and the server key are for the loopback test only.
    let ca = reqwest::Certificate::from_der(include_bytes!("fixtures/test-ca.der")).unwrap();
    let server_cert = include_bytes!("fixtures/test-origin.der").to_vec().into();
    let server_key =
        PrivatePkcs8KeyDer::from(include_bytes!("fixtures/test-origin-key.der").to_vec());
    let server = ServerConfig::builder()
        .with_no_client_auth()
        .with_single_cert(vec![server_cert], server_key.into())
        .unwrap();
    let https_origin = tokio::spawn(async move {
        let (stream, _) = origin.accept().await.unwrap();
        let mut stream = TlsAcceptor::from(Arc::new(server))
            .accept(stream)
            .await
            .unwrap();
        let request = request_headers(&mut stream).await;
        assert!(request.starts_with("GET /status HTTP/1.1\r\n"));
        assert!(
            !request
                .to_ascii_lowercase()
                .contains("proxy-authorization:")
        );
        stream
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 11\r\nConnection: close\r\n\r\n{\"ok\":true}")
            .await
            .unwrap();
        stream.shutdown().await.unwrap();
    });
    let connect_proxy = tokio::spawn(async move {
        let (mut stream, _) = proxy.accept().await.unwrap();
        let request = request_headers(&mut stream).await;
        assert!(request.starts_with(&format!("CONNECT {origin_addr} HTTP/1.1\r\n")));
        assert!(
            request
                .lines()
                .any(|line| line.eq_ignore_ascii_case(AUTHORIZATION))
        );
        let mut origin = TcpStream::connect(origin_addr).await.unwrap();
        stream
            .write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n")
            .await
            .unwrap();
        copy_bidirectional(&mut stream, &mut origin).await.unwrap();
    });

    let proxy_url = format!("http://nkotsu-user:proxy-secret@{proxy_addr}");
    let transport = ApiClient::client_builder()
        .add_root_certificate(ca)
        .proxy(reqwest::Proxy::https(proxy_url).unwrap())
        .build()
        .unwrap();
    let cli = Cli::parse_from(["nkotsu", "--no-cache", "--timeout", "2", "status"]);
    let client = ApiClient::with_client(&cli, transport);
    let value: serde_json::Value = client
        .json(format!("https://{origin_addr}/status"), Policy::Live)
        .await
        .unwrap();
    assert_eq!(value, serde_json::json!({"ok": true}));
    timeout(Duration::from_secs(2), async {
        https_origin.await.unwrap();
        connect_proxy.await.unwrap();
    })
    .await
    .unwrap();
}
