use crate::{
    client::{ApiClient, Format, Policy},
    error::Error,
};
use chrono::{Datelike, Days, Duration, NaiveDate, NaiveDateTime, TimeZone, Timelike};

/// 営業日が終わる翌日04:00を、営業日の0時からの分で表す。
pub const SERVICE_DAY_END: u32 = 28 * 60;

pub fn now() -> chrono::DateTime<chrono_tz::Tz> {
    chrono::Utc::now().with_timezone(&chrono_tz::Asia::Tokyo)
}
pub fn service_date(now: chrono::DateTime<chrono_tz::Tz>) -> NaiveDate {
    (now - Duration::hours(4)).date_naive()
}
pub fn service_minutes(n: chrono::DateTime<chrono_tz::Tz>) -> u32 {
    (if n.hour() < 4 {
        n.hour() + 24
    } else {
        n.hour()
    }) * 60
        + n.minute()
}
pub fn departure(date: NaiveDate, minutes: u32) -> String {
    let instant = date.and_time(chrono::NaiveTime::MIN) + Duration::minutes(i64::from(minutes));
    chrono_tz::Asia::Tokyo
        .from_local_datetime(&instant)
        .single()
        .map(|d| d.to_rfc3339())
        .unwrap_or_default()
}

pub fn script_value(source: &str, key: &str) -> Result<serde_json::Value, Error> {
    let tail = source
        .match_indices(key)
        .find_map(|(start, _)| {
            source[start + key.len()..]
                .trim_start()
                .strip_prefix([':', '='])
        })
        .ok_or_else(|| Error::Parse(format!("設定項目 {key} がありません")))?
        .trim_start();
    let end = if tail.starts_with('[') {
        tail.find(']').map(|i| i + 1)
    } else if let Some(tail) = tail.strip_prefix('"') {
        tail.find('"').map(|i| i + 2)
    } else {
        None
    }
    .ok_or_else(|| Error::Parse(format!("設定項目 {key} の形式が不正です")))?;
    serde_json::from_str(&tail[..end]).map_err(|e| Error::Parse(e.to_string()))
}

/// 地下鉄の営業日に適用するダイヤ。
#[derive(Debug, Clone, PartialEq)]
pub struct SubwayDay {
    pub date: NaiveDate,
    pub day_type: String,
    /// 前の営業日の夜から終夜運転が続いている。
    pub after_all_night: bool,
    /// この営業日の夜に終夜運転がある。
    pub all_night: bool,
}

pub async fn bus_day(client: &ApiClient, date: NaiveDate) -> Result<String, Error> {
    let path = "/rp/Jassets/js/bus/station_setting.js";
    let settings = client
        .get(client.site(path), Policy::Master, Format::Script)
        .await?;

    day_type(&settings.body, date, false)
}

pub async fn subway_day(client: &ApiClient, date: NaiveDate) -> Result<SubwayDay, Error> {
    let path = "/rp/Jassets/js/subway/subway_setting.js";
    let settings = client
        .get(client.site(path), Policy::Master, Format::Script)
        .await?;

    subway_day_from(&settings.body, date)
}

fn subway_day_from(settings: &str, date: NaiveDate) -> Result<SubwayDay, Error> {
    Ok(SubwayDay {
        date,
        day_type: day_type(settings, date, true)?,
        after_all_night: period_contains(settings, "allnight", date - Days::new(1))?,
        all_night: period_contains(settings, "allnight", date)?,
    })
}

fn period_contains(settings: &str, prefix: &str, date: NaiveDate) -> Result<bool, Error> {
    let start = script_value(settings, &format!("{prefix}_start"))?;
    let end = script_value(settings, &format!("{prefix}_end"))?;
    let parse = |v: &serde_json::Value| {
        NaiveDateTime::parse_from_str(v.as_str().unwrap_or(""), "%Y/%m/%d %H:%M:%S")
            .map(|instant| instant.date())
            .map_err(|e| Error::Parse(e.to_string()))
    };

    // 公式設定は午前3時開始の期間を含むため、4時間引くと前日から適用されてしまう。
    Ok((parse(&start)?..parse(&end)?).contains(&date))
}

fn day_type(settings: &str, date: NaiveDate, subway: bool) -> Result<String, Error> {
    if subway && period_contains(settings, "new_year", date)? {
        return Ok("年末年始".into());
    }
    let special = script_value(settings, "special_holiday_dates")?;
    let formatted = date.format("%Y/%m/%d").to_string();
    if !special.is_array() {
        return Err(Error::Parse("休日設定が配列ではありません".into()));
    }
    let special_holiday = special
        .as_array()
        .is_some_and(|a| a.iter().any(|d| d.as_str() == Some(&formatted)));
    let holidays = include_str!("../data/holidays.txt");
    let first = holidays
        .lines()
        .next()
        .and_then(|d| NaiveDate::parse_from_str(d, "%Y-%m-%d").ok());
    let last = holidays
        .lines()
        .last()
        .and_then(|d| NaiveDate::parse_from_str(d, "%Y-%m-%d").ok());
    if !special_holiday
        && (first.is_none_or(|d| date.year() < d.year())
            || last.is_none_or(|d| date.year() > d.year()))
    {
        return Err(Error::Arguments(
            "祝日カレンダーの対象年外です。--day を指定してください".into(),
        ));
    }
    let holiday = special_holiday
        || holidays.lines().any(|d| d == date.to_string())
        || date.weekday() == chrono::Weekday::Sun;
    Ok(if holiday {
        if subway {
            "土休日"
        } else {
            "日曜・休日"
        }
    } else if date.weekday() == chrono::Weekday::Sat {
        if subway { "土休日" } else { "土曜" }
    } else {
        "平日"
    }
    .into())
}

#[cfg(test)]
mod tests {
    use super::*;

    const PROPERTY_SETTINGS: &str = r#"
        JSSUBWAYSET = {
            new_year_start: "2026/12/31 03:00:00",
            new_year_end: "2027/01/04 04:00:00",
            allnight_start: "9999/12/31 03:00:00",
            allnight_end: "9999/01/01 06:00:00",
            special_holiday_dates: [
                "2026/12/29", "2026/12/30", "2026/12/31",
                "2027/01/01", "2027/01/02", "2027/01/03"
            ]
        };
    "#;

    const ASSIGNMENT_SETTINGS: &str = r#"
        JSSUBWAYSET = {};
        JSSUBWAYSET.new_year_start = "2026/12/31 03:00:00";
        JSSUBWAYSET.new_year_end = "2027/01/04 04:00:00";
        JSSUBWAYSET.allnight_start = "9999/12/31 03:00:00";
        JSSUBWAYSET.allnight_end = "9999/01/01 06:00:00";
        JSSUBWAYSET.special_holiday_dates = [
            "2026/12/29", "2026/12/30", "2026/12/31",
            "2027/01/01", "2027/01/02", "2027/01/03"
        ];
    "#;

    fn assert_year_end_day_types(settings: &str) {
        let expected = [
            ("2026-12-28", "平日"),
            ("2026-12-29", "土休日"),
            ("2026-12-30", "土休日"),
            ("2026-12-31", "年末年始"),
            ("2027-01-01", "年末年始"),
            ("2027-01-02", "年末年始"),
            ("2027-01-03", "年末年始"),
            ("2027-01-04", "平日"),
        ];

        let actual = expected.map(|(date, _)| {
            let day = day_type(settings, date.parse().unwrap(), true);
            (date, day.unwrap_or_else(|error| format!("{error:?}")))
        });

        assert_eq!(actual, expected.map(|(date, day)| (date, day.to_owned())));
    }

    #[test]
    fn year_end_day_types_from_property_settings() {
        assert_year_end_day_types(PROPERTY_SETTINGS);
    }

    #[test]
    fn year_end_day_types_from_assignment_settings() {
        assert_year_end_day_types(ASSIGNMENT_SETTINGS);
    }

    #[test]
    fn all_night_is_added_to_the_day_type_around_the_night_it_runs() {
        let settings = ASSIGNMENT_SETTINGS
            .replace("9999/12/31 03:00:00", "2026/12/31 03:00:00")
            .replace("9999/01/01 06:00:00", "2027/01/01 06:00:00");

        let expected = [
            ("2026-12-30", "土休日", false, false),
            ("2026-12-31", "年末年始", false, true),
            ("2027-01-01", "年末年始", true, false),
            ("2027-01-02", "年末年始", false, false),
        ];

        for (date, day_type, after_all_night, all_night) in expected {
            let date = date.parse().unwrap();
            assert_eq!(
                subway_day_from(&settings, date).unwrap(),
                SubwayDay {
                    date,
                    day_type: day_type.into(),
                    after_all_night,
                    all_night,
                }
            );
        }
    }
}
