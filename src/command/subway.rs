use crate::{
    api,
    cli::{Subway, SubwayDayType, SubwayFilter},
    client::ApiClient,
    error::Error,
    model::{Data, Departure, Place, ResultData, Timetable},
    time::{SERVICE_DAY_END, SubwayDay},
};
use chrono::Datelike;
pub async fn run(client: &ApiClient, command: &Subway) -> Result<ResultData, Error> {
    run_at(client, command, crate::time::now()).await
}

async fn run_at(
    client: &ApiClient,
    command: &Subway,
    now: chrono::DateTime<chrono_tz::Tz>,
) -> Result<ResultData, Error> {
    if let Subway::Station { station } = command {
        return super::places::station(client, station).await;
    }
    let (input, filter, after, limit, next) = match command {
        Subway::Station { .. } => unreachable!(),
        Subway::Timetable {
            station,
            filter,
            after,
            limit,
        } => (station, filter, *after, *limit, false),
        Subway::Next {
            station,
            filter,
            at,
            limit,
        } => (
            station,
            filter,
            Some(at.unwrap_or_else(|| crate::time::service_minutes(now))),
            Some(*limit),
            true,
        ),
    };
    let station = api::subway::station(client, input).await?;
    let date = crate::time::service_date(now);
    let day = match filter.day {
        Some(day) => SubwayDay {
            date,
            day_type: match day {
                SubwayDayType::Weekday => "平日",
                SubwayDayType::Holiday => "土休日",
                SubwayDayType::NewYear => "年末年始",
                SubwayDayType::AllNight => "終夜",
            }
            .into(),
            after_all_night: false,
            all_night: false,
        },
        None => crate::time::subway_day(client, date).await?,
    };
    let mut departures = api::subway::timetable(
        client,
        &station,
        &day,
        filter.line.as_deref(),
        filter.direction.as_deref(),
    )
    .await?;
    if let Some(after) = after {
        departures.retain(|d| d.minutes >= after);
    }

    let is_today = |d: &Departure| d.minutes < SERVICE_DAY_END;
    let remaining_today = departures.iter().filter(|d| is_today(d)).count();
    let mut result = ResultData::new(Data::Timetable(Timetable {
        station: station.clone(),
        scheduled: true,
        service_date: date.to_string(),
        day_type: day.day_type.clone(),
        departures,
    }));
    if next && remaining_today < limit.unwrap_or(5) as usize {
        let tomorrow = date
            .succ_opt()
            .ok_or_else(|| Error::Arguments("日付が範囲外です".into()))?;
        let fetch = async {
            let mut day = crate::time::subway_day(client, tomorrow).await?;
            day.after_all_night |= matches!(filter.day, Some(SubwayDayType::AllNight));
            api::subway::timetable(
                client,
                &station,
                &day,
                filter.line.as_deref(),
                filter.direction.as_deref(),
            )
            .await
        }
        .await;
        match fetch {
            Ok(ds) => {
                if let Data::Timetable(t) = &mut result.data {
                    // 終夜の時刻表の04:00以降は、翌営業日の便にも含まれる。
                    t.departures.retain(is_today);
                    t.departures.extend(ds);
                }
            }
            Err(e) => result.fail(tomorrow.to_string(), e),
        }
    }
    if filter.day.is_none() && has_unscheduled_all_night(client, &station, &day, filter).await {
        result.hints.push(
            "12月31日の夜は、終夜の時刻表が別にあります。--day all-night で確認できます".into(),
        );
    }
    if let Some(limit) = limit
        && let Data::Timetable(t) = &mut result.data
    {
        t.departures.truncate(limit as usize);
    }
    Ok(result)
}

/// 大晦日の営業日に、公式設定で有効になっていない終夜の時刻表があるか。
async fn has_unscheduled_all_night(
    client: &ApiClient,
    station: &Place,
    day: &SubwayDay,
    filter: &SubwayFilter,
) -> bool {
    if day.all_night || (day.date.month(), day.date.day()) != (12, 31) {
        return false;
    }

    let all_night = SubwayDay {
        day_type: "終夜".into(),
        ..day.clone()
    };
    api::subway::timetable(
        client,
        station,
        &all_night,
        filter.line.as_deref(),
        filter.direction.as_deref(),
    )
    .await
    .is_ok_and(|departures| !departures.is_empty())
}

#[cfg(test)]
mod tests;
