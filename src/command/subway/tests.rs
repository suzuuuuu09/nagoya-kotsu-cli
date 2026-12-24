use super::run_at;
use crate::{
    cli::{Cli, Command},
    client::ApiClient,
    model::{Data, Departure, ResultData},
};
use chrono::TimeZone;
use clap::Parser;

const STATIONS: &str = r#"[{"id":"1","name":"駅"}]"#;

const SETTINGS: &str = r#"
    JSSUBWAYSET.new_year_start = "2026/12/31 03:00:00";
    JSSUBWAYSET.new_year_end = "2027/01/04 04:00:00";
    JSSUBWAYSET.allnight_start = "9999/12/31 03:00:00";
    JSSUBWAYSET.allnight_end = "9999/01/01 06:00:00";
    JSSUBWAYSET.special_holiday_dates = [
        "2026/12/29", "2026/12/30", "2026/12/31", "2027/01/01", "2027/01/02", "2027/01/03"
    ];
"#;

/// 日本時間を `now`（YYYY-MM-DD HH:MM）に固定し、`diagram` だけを持つ駅でコマンドを実行する。
async fn run(settings: &str, diagram: &str, now: &str, args: &[&str]) -> ResultData {
    let cli = Cli::parse_from([&["nkotsu", "--no-cache", "subway"], args].concat());
    let client = ApiClient::with_site_responses(
        &cli,
        &[
            (
                "/station_data/station_subway_infos/station_master.json",
                STATIONS,
            ),
            (
                "/station_data/station_subway_infos/diagrams/1.json",
                diagram,
            ),
            ("/rp/Jassets/js/subway/subway_setting.js", settings),
        ],
    );
    let Command::Subway { command } = &cli.command else {
        unreachable!()
    };
    let now = chrono::NaiveDateTime::parse_from_str(now, "%Y-%m-%d %H:%M").unwrap();
    let now = chrono_tz::Asia::Tokyo.from_local_datetime(&now).unwrap();

    run_at(&client, command, now).await.unwrap()
}

fn departures(result: &ResultData) -> &[Departure] {
    let Data::Timetable(timetable) = &result.data else {
        panic!("時刻表ではありません")
    };
    &timetable.departures
}

async fn destinations(diagram: &str) -> Vec<Option<String>> {
    let args = ["timetable", "駅", "--day", "weekday"];
    let result = run(SETTINGS, diagram, "2026-12-24 12:00", &args).await;

    departures(&result)
        .iter()
        .map(|d| d.destination.clone())
        .collect()
}

#[tokio::test]
async fn express_trains_show_the_destination_of_their_symbol() {
    let diagram = r#"{"鶴舞線":[{
        "RAILWAY":"上小田井・犬山方面",
        "DIAGRAM":{"平日":{"7":["01","09","17"]}},
        "DESTINATION":{"平日":{"7":["*岩","*犬","扶"]}},
        "NOTES":{"平日":["犬…犬山行  岩…岩倉行  扶…扶桑行","（＊は上小田井から急行）"]}
    }]}"#;

    let expected = ["岩倉", "犬山", "扶桑"].map(|d| Some(d.to_owned()));
    assert_eq!(destinations(diagram).await, expected);
}
