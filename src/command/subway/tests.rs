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

#[tokio::test]
async fn transfer_guidance_does_not_replace_a_destination_in_the_legend() {
    let diagram = r#"{"名城線・名港線":[{
        "RAILWAY":"新瑞橋・金山方面[右回り]",
        "DIAGRAM":{"平日":{"0":["04","16"]}},
        "DESTINATION":{"平日":{"0":["名",""]}},
        "NOTES":{"平日":[
            "名…名古屋大学行  無印…名城線右回り",
            "名古屋港方面へお越しの方は金山駅でお乗り換え下さい"
        ]}
    }]}"#;

    let expected = ["名古屋大学", "名城線右回り"].map(|d| Some(d.to_owned()));
    assert_eq!(destinations(diagram).await, expected);
}

#[tokio::test]
async fn unmarked_trains_do_not_run_to_a_destination_that_has_its_own_symbol() {
    for (line, railway, legend, expected) in [
        (
            "鶴舞線",
            "赤池・豊田市方面",
            "豊…豊田市行  八…八事行",
            "赤池",
        ),
        (
            "鶴舞線",
            "伏見・上小田井・犬山方面",
            "犬…犬山行  岩…岩倉行",
            "上小田井",
        ),
        (
            "上飯田線",
            "上飯田・小牧・犬山方面",
            "犬…犬山行  小…小牧行",
            "上飯田",
        ),
        ("鶴舞線", "豊田市方面", "", "豊田市"),
        ("東山線", "東山公園・藤が丘方面", "星…星ヶ丘行", "藤が丘"),
    ] {
        let diagram = format!(
            r#"{{"{line}":[{{
                "RAILWAY":"{railway}",
                "DIAGRAM":{{"平日":{{"9":["00"]}}}},
                "DESTINATION":{{"平日":{{"9":[""]}}}},
                "NOTES":{{"平日":["{legend}"]}}
            }}]}}"#
        );

        assert_eq!(
            destinations(&diagram).await,
            [Some(expected.to_owned())],
            "{line} {railway}"
        );
    }
}

/// 2026年12月31日の夜を終夜運転にした設定。
fn all_night_settings() -> String {
    SETTINGS
        .replace("9999/12/31 03:00:00", "2026/12/31 03:00:00")
        .replace("9999/01/01 06:00:00", "2027/01/01 06:00:00")
}

/// 終夜の0〜5時台は1月1日の便で、通常の0:09発は終夜運転では走らない。
/// 終夜の表がない路線は、終夜運転の日も通常どおり走る。
const ALL_NIGHT_DIAGRAM: &str = r#"{
    "上飯田線":[{"RAILWAY":"平安通方面","DIAGRAM":{"平日":{"5":[1]},"土休日":{"0":[19],"5":[25],"12":[5]}}}],
    "名城線・名港線":[{"RAILWAY":"右回り","DIAGRAM":{
        "平日":{"5":[2]},
        "土休日":{"0":["09"],"5":["51"],"6":["01"],"12":["00"],"22":["30"]},
        "終夜":{"0":["20"],"2":["35"],"4":["35"],"5":["15","51"],"22":["30"]}
    }}]
}"#;

fn schedule(result: &ResultData) -> Vec<[&str; 4]> {
    departures(result)
        .iter()
        .map(|d| {
            [
                d.departure.strip_suffix(":00+09:00").unwrap(),
                &d.service_date,
                &d.time,
                &d.day_type,
            ]
        })
        .collect()
}

#[tokio::test]
async fn all_night_service_keeps_daytime_trains_of_new_years_eve() {
    let args = ["timetable", "駅"];
    let result = run(
        &all_night_settings(),
        ALL_NIGHT_DIAGRAM,
        "2026-12-31 12:00",
        &args,
    )
    .await;

    assert_eq!(
        schedule(&result),
        [
            ["2026-12-31T05:25", "2026-12-31", "05:25", "土休日"],
            ["2026-12-31T05:51", "2026-12-31", "05:51", "土休日"],
            ["2026-12-31T06:01", "2026-12-31", "06:01", "土休日"],
            ["2026-12-31T12:00", "2026-12-31", "12:00", "土休日"],
            ["2026-12-31T12:05", "2026-12-31", "12:05", "土休日"],
            ["2026-12-31T22:30", "2026-12-31", "22:30", "終夜"],
            ["2027-01-01T00:19", "2026-12-31", "24:19", "土休日"],
            ["2027-01-01T00:20", "2026-12-31", "24:20", "終夜"],
            ["2027-01-01T02:35", "2026-12-31", "26:35", "終夜"],
        ]
    );
    let Data::Timetable(timetable) = &result.data else {
        unreachable!()
    };
    assert_eq!(timetable.day_type, "年末年始");
}

#[tokio::test]
async fn all_night_service_continues_into_the_morning_of_new_years_day() {
    let args = ["timetable", "駅", "--after", "04:00", "--limit", "6"];
    let result = run(
        &all_night_settings(),
        ALL_NIGHT_DIAGRAM,
        "2027-01-01 04:00",
        &args,
    )
    .await;

    assert_eq!(
        schedule(&result),
        [
            ["2027-01-01T04:35", "2027-01-01", "04:35", "終夜"],
            ["2027-01-01T05:15", "2027-01-01", "05:15", "終夜"],
            ["2027-01-01T05:25", "2027-01-01", "05:25", "土休日"],
            ["2027-01-01T05:51", "2027-01-01", "05:51", "終夜"],
            ["2027-01-01T06:01", "2027-01-01", "06:01", "土休日"],
            ["2027-01-01T12:00", "2027-01-01", "12:00", "土休日"],
        ]
    );
}

#[tokio::test]
async fn next_crosses_from_all_night_service_into_new_years_day_without_duplicates() {
    let expected = [
        ["2027-01-01T02:35", "2026-12-31", "26:35", "終夜"],
        ["2027-01-01T04:35", "2027-01-01", "04:35", "終夜"],
        ["2027-01-01T05:15", "2027-01-01", "05:15", "終夜"],
        ["2027-01-01T05:25", "2027-01-01", "05:25", "土休日"],
        ["2027-01-01T05:51", "2027-01-01", "05:51", "終夜"],
        ["2027-01-01T06:01", "2027-01-01", "06:01", "土休日"],
    ];

    for (settings, day) in [
        (all_night_settings(), &[][..]),
        (SETTINGS.to_owned(), &["--day", "all-night"]),
    ] {
        let args = [&["next", "駅", "--limit", "6"], day].concat();
        let result = run(&settings, ALL_NIGHT_DIAGRAM, "2027-01-01 01:00", &args).await;
        assert_eq!(schedule(&result), expected, "{day:?}");
    }
}

#[tokio::test]
async fn all_night_table_without_morning_trains_still_replaces_the_early_morning() {
    let diagram = r#"{"鶴舞線":[{"RAILWAY":"岩倉・犬山方面","DIAGRAM":{
        "土休日":{"5":["53"],"6":["00"],"23":["24"]},
        "終夜":{"0":[],"5":[],"23":["24"]}
    }}]}"#;
    let args = ["next", "駅", "--limit", "2"];
    let result = run(&all_night_settings(), diagram, "2026-12-31 23:00", &args).await;

    assert_eq!(
        schedule(&result),
        [
            ["2026-12-31T23:24", "2026-12-31", "23:24", "終夜"],
            ["2027-01-01T06:00", "2027-01-01", "06:00", "土休日"],
        ]
    );
}

#[tokio::test]
async fn all_night_timetable_dates_morning_trains_on_the_next_day() {
    let args = ["timetable", "駅", "--day", "all-night"];
    let result = run(SETTINGS, ALL_NIGHT_DIAGRAM, "2026-12-31 12:00", &args).await;

    assert_eq!(
        schedule(&result),
        [
            ["2026-12-31T22:30", "2026-12-31", "22:30", "終夜"],
            ["2027-01-01T00:20", "2026-12-31", "24:20", "終夜"],
            ["2027-01-01T02:35", "2026-12-31", "26:35", "終夜"],
            ["2027-01-01T04:35", "2027-01-01", "04:35", "終夜"],
            ["2027-01-01T05:15", "2027-01-01", "05:15", "終夜"],
            ["2027-01-01T05:51", "2027-01-01", "05:51", "終夜"],
        ]
    );
}

#[tokio::test]
async fn unscheduled_all_night_timetable_is_announced_only_on_new_years_eve() {
    let all_night = all_night_settings();
    for (settings, now, args, announced) in [
        (SETTINGS, "2026-12-31 04:00", &["timetable", "駅"][..], true),
        (SETTINGS, "2027-01-01 03:59", &["next", "駅"], true),
        (SETTINGS, "2026-12-31 03:59", &["next", "駅"], false),
        (SETTINGS, "2027-01-01 04:00", &["next", "駅"], false),
        (
            SETTINGS,
            "2026-12-31 12:00",
            &["next", "駅", "--line", "上飯田線"],
            false,
        ),
        (
            SETTINGS,
            "2026-12-31 12:00",
            &["next", "駅", "--day", "holiday"],
            false,
        ),
        (&all_night, "2026-12-31 12:00", &["next", "駅"], false),
    ] {
        let result = run(settings, ALL_NIGHT_DIAGRAM, now, args).await;

        let hints = result.hints.join("\n");
        assert_eq!(
            hints.contains("--day all-night"),
            announced,
            "{now} {args:?}: {hints}"
        );
        assert!(
            departures(&result).iter().all(|d| d.day_type != "終夜") || !announced,
            "{now} {args:?}"
        );
    }
}
