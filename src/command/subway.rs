use crate::{
    api,
    cli::{Subway, SubwayDayType},
    client::ApiClient,
    error::Error,
    model::{Data, Departure, ResultData, Timetable},
    time::{SERVICE_DAY_END, SubwayDay},
};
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
        day_type: day.day_type,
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
    if let Some(limit) = limit
        && let Data::Timetable(t) = &mut result.data
    {
        t.departures.truncate(limit as usize);
    }
    Ok(result)
}

#[cfg(test)]
mod tests;
