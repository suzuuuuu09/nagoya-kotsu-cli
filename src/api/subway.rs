use crate::{
    api::{Diagram, choose, departures, id, null_default, text},
    client::{ApiClient, Policy},
    error::Error,
    model::{Departure, Place},
    time::{SERVICE_DAY_END, SubwayDay},
};
use serde::Deserialize;
use std::collections::BTreeMap;

#[derive(Default, Deserialize)]
struct Station {
    #[serde(default, deserialize_with = "id")]
    id: String,
    #[serde(default, deserialize_with = "text")]
    name: String,
    #[serde(default, deserialize_with = "null_default")]
    codes: Vec<String>,
}
pub async fn station(client: &ApiClient, input: &str) -> Result<Place, Error> {
    let input = super::place::checked_input(input, Some(crate::cli::PlaceType::Subway))?;
    let names: Vec<Station> = client
        .json(
            client.site("/station_data/station_subway_infos/station_master.json"),
            Policy::Master,
        )
        .await?;
    let i = super::place::choose(&input, crate::cli::PlaceType::Subway, &names, |s| {
        s.name.clone()
    })?;
    let s = &names[i];
    Ok(Place {
        name: s.name.clone(),
        kind: "subway".into(),
        id: s.id.clone(),
        latitude: 0.0,
        longitude: 0.0,
        search_name: format!("{}(名古屋市地下鉄)", s.name),
        codes: s.codes.clone(),
    })
}
pub async fn timetable(
    client: &ApiClient,
    station: &Place,
    day: &SubwayDay,
    line: Option<&str>,
    direction: Option<&str>,
) -> Result<Vec<Departure>, Error> {
    let data: BTreeMap<String, Option<Vec<Diagram>>> = client
        .json(
            client.site(&format!(
                "/station_data/station_subway_infos/diagrams/{}.json",
                station.id
            )),
            Policy::Timetable,
        )
        .await?;
    let lines: Vec<_> = data.keys().cloned().collect();
    let selected = if let Some(line) = line {
        Some(lines[choose(line, &lines, Clone::clone)?].clone())
    } else {
        None
    };
    let diagrams: Vec<_> = data
        .iter()
        .filter(|(l, _)| selected.as_ref().is_none_or(|s| s == *l))
        .flat_map(|(l, ds)| ds.iter().flatten().map(move |d| (l, d)))
        .collect();
    let directions: Vec<_> = diagrams
        .iter()
        .flat_map(|(_, d)| [d.direction.clone(), d.railway.clone()])
        .filter(|s| !s.is_empty())
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect();
    let selected_direction = if let Some(value) = direction {
        Some(directions[choose(value, &directions, Clone::clone)?].clone())
    } else {
        None
    };
    let mut result = Vec::new();
    for (line, dia) in diagrams {
        if selected_direction
            .as_ref()
            .is_some_and(|d| d != &dia.direction && d != &dia.railway)
        {
            continue;
        }

        // 公式サイトも方面ごとに判定し、年末年始のデータがなければ土休日の時刻表を開く。
        let day_type = if day.day_type == "年末年始" && !dia.times.contains_key("年末年始")
        {
            "土休日"
        } else {
            &day.day_type
        };
        let mut found = departures(dia, line, day.date, day_type)?;
        replace_all_night_hours(&mut found, dia, line, day)?;
        result.extend(found);
    }
    result.sort_by_key(|d| d.minutes);
    Ok(result)
}

/// 公式設定の終夜期間が終わる06:00を、0時からの分で表す。
const ALL_NIGHT_END: u32 = 6 * 60;

/// 終夜の時刻表がある方面では、最初の終夜の便の時台から06:00までを終夜の便へ置き換える。
///
/// 通常の時刻表にも同じ列車が終着駅を変えて載っているため、足し合わせると重複する。
fn replace_all_night_hours(
    regular: &mut Vec<Departure>,
    dia: &Diagram,
    line: &str,
    day: &SubwayDay,
) -> Result<(), Error> {
    if day.all_night {
        let tonight = departures(dia, line, day.date, "終夜")?;
        if let Some(first) = tonight.first() {
            regular.retain(|d| d.minutes / 60 < first.minutes / 60);
        }
        regular.extend(tonight.into_iter().filter(|d| d.minutes < SERVICE_DAY_END));
    }

    if day.after_all_night {
        let last_night = departures(dia, line, day.date - chrono::Days::new(1), "終夜")?;
        if !last_night.is_empty() {
            regular.retain(|d| d.minutes >= ALL_NIGHT_END);
        }
        regular.extend(
            last_night
                .into_iter()
                .filter(|d| d.minutes >= SERVICE_DAY_END)
                .map(|d| Departure {
                    minutes: d.minutes - 24 * 60,
                    ..d
                }),
        );
    }
    Ok(())
}
