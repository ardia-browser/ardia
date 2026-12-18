use std::collections::HashMap;

use chrono::{Datelike, Local, NaiveDate, TimeZone};

const DAY_MS: i64 = 86_400_000;
const WEEKDAYS: [&str; 7] = [
    "Sunday",
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
];
const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

fn local_date<Tz: TimeZone>(ms: i64, zone: &Tz) -> Option<NaiveDate> {
    zone.timestamp_millis_opt(ms)
        .earliest()
        .map(|at| at.date_naive())
}

fn midnight_of<Tz: TimeZone>(date: NaiveDate, zone: &Tz) -> Option<i64> {
    let midnight = date.and_hms_opt(0, 0, 0)?;
    let mapped = zone.from_local_datetime(&midnight);
    if let Some(at) = mapped.earliest() {
        return Some(at.timestamp_millis());
    }
    (1..=3)
        .filter_map(|hour| date.and_hms_opt(hour, 0, 0))
        .find_map(|later| zone.from_local_datetime(&later).earliest())
        .map(|at| at.timestamp_millis())
}

pub fn day_start_in<Tz: TimeZone>(ms: i64, zone: &Tz) -> i64 {
    local_date(ms, zone)
        .and_then(|date| midnight_of(date, zone))
        .unwrap_or(ms)
}

pub fn next_day_start_in<Tz: TimeZone>(start: i64, zone: &Tz) -> i64 {
    local_date(start, zone)
        .and_then(|date| date.succ_opt())
        .and_then(|next| midnight_of(next, zone))
        .filter(|next| *next > start)
        .unwrap_or(start + DAY_MS)
}

pub fn calendar_days_between<Tz: TimeZone>(at: i64, now: i64, zone: &Tz) -> i64 {
    match (local_date(at, zone), local_date(now, zone)) {
        (Some(from), Some(to)) => (to - from).num_days(),
        _ => (now - at).div_euclid(DAY_MS),
    }
}

pub fn day_title_in<Tz: TimeZone>(start: i64, now: i64, zone: &Tz) -> String {
    let (Some(day), Some(today)) = (local_date(start, zone), local_date(now, zone)) else {
        return String::new();
    };
    if day == today {
        return "Today".into();
    }
    if today.pred_opt() == Some(day) {
        return "Yesterday".into();
    }
    let weekday = WEEKDAYS[day.weekday().num_days_from_sunday() as usize];
    let month = MONTHS[day.month0() as usize];
    if day.year() == today.year() {
        format!("{weekday}, {month} {}", day.day())
    } else {
        format!("{weekday}, {month} {}, {}", day.day(), day.year())
    }
}

pub fn day_title(start: i64, now: i64) -> String {
    day_title_in(start, now, &Local)
}

#[derive(Clone, Debug, PartialEq)]
pub struct DayGroup<T> {
    pub start: i64,
    pub title: String,
    pub items: Vec<T>,
}

struct Day<T> {
    group: DayGroup<T>,
    ordered: bool,
    last: i64,
}

pub fn day_groups<T>(
    items: Vec<T>,
    now: i64,
    time_of: impl Fn(&T) -> Option<i64>,
) -> Vec<DayGroup<T>> {
    day_groups_in(items, now, time_of, &Local)
}

pub fn day_groups_in<T, Tz: TimeZone>(
    items: Vec<T>,
    now: i64,
    time_of: impl Fn(&T) -> Option<i64>,
    zone: &Tz,
) -> Vec<DayGroup<T>> {
    let time_at = |item: &T| time_of(item).unwrap_or(now);
    let mut days: Vec<Day<T>> = Vec::new();
    let mut by_start: HashMap<i64, usize> = HashMap::new();
    let mut span: Option<(i64, i64, usize)> = None;
    for item in items {
        let at = time_at(&item);
        let index = match span {
            Some((from, to, index)) if at >= from && at < to => index,
            _ => {
                let from = day_start_in(at, zone);
                let to = next_day_start_in(from, zone);
                let index = *by_start.entry(from).or_insert_with(|| {
                    days.push(Day {
                        group: DayGroup {
                            start: from,
                            title: day_title_in(from, now, zone),
                            items: Vec::new(),
                        },
                        ordered: true,
                        last: i64::MAX,
                    });
                    days.len() - 1
                });
                span = Some((from, to, index));
                index
            }
        };
        let day = &mut days[index];
        if at > day.last {
            day.ordered = false;
        }
        day.last = at;
        day.group.items.push(item);
    }
    days.sort_by_key(|a| std::cmp::Reverse(a.group.start));
    days.into_iter()
        .map(|mut day| {
            if !day.ordered {
                day.group
                    .items
                    .sort_by_key(|item| std::cmp::Reverse(time_at(item)));
            }
            day.group
        })
        .collect()
}

pub fn next_rollover(now: i64) -> i64 {
    next_day_start_in(day_start_in(now, &Local), &Local) + 1000
}

#[cfg(test)]
pub(crate) mod zones {
    use chrono::{FixedOffset, MappedLocalTime, NaiveDate, NaiveDateTime, Offset, TimeZone, Utc};

    #[derive(Clone, Copy, Debug)]
    pub struct Eastern;

    #[derive(Clone, Copy, Debug)]
    pub struct EasternOffset(FixedOffset);

    impl Offset for EasternOffset {
        fn fix(&self) -> FixedOffset {
            self.0
        }
    }

    fn summer(utc: &NaiveDateTime) -> bool {
        let year = chrono::Datelike::year(utc);
        let starts = second_sunday(year, 3).and_hms_opt(7, 0, 0);
        let ends = first_sunday(year, 11).and_hms_opt(6, 0, 0);
        matches!((starts, ends), (Some(starts), Some(ends)) if *utc >= starts && *utc < ends)
    }

    fn nth_sunday(year: i32, month: u32, nth: u32) -> NaiveDate {
        NaiveDate::from_weekday_of_month_opt(year, month, chrono::Weekday::Sun, nth as u8)
            .unwrap_or_default()
    }

    fn second_sunday(year: i32, month: u32) -> NaiveDate {
        nth_sunday(year, month, 2)
    }

    fn first_sunday(year: i32, month: u32) -> NaiveDate {
        nth_sunday(year, month, 1)
    }

    fn offset(hours: i32) -> EasternOffset {
        EasternOffset(FixedOffset::west_opt(hours * 3600).unwrap_or(Utc.fix()))
    }

    impl TimeZone for Eastern {
        type Offset = EasternOffset;

        fn from_offset(_: &EasternOffset) -> Eastern {
            Eastern
        }

        fn offset_from_local_date(&self, local: &NaiveDate) -> MappedLocalTime<EasternOffset> {
            match local.and_hms_opt(12, 0, 0) {
                Some(noon) => self.offset_from_local_datetime(&noon),
                None => MappedLocalTime::None,
            }
        }

        fn offset_from_local_datetime(
            &self,
            local: &NaiveDateTime,
        ) -> MappedLocalTime<EasternOffset> {
            let fits: Vec<EasternOffset> = [offset(4), offset(5)]
                .into_iter()
                .filter(|candidate| {
                    let utc = *local - candidate.0;
                    self.offset_from_utc_datetime(&utc).0 == candidate.0
                })
                .collect();
            match fits.as_slice() {
                [one] => MappedLocalTime::Single(*one),
                [first, second] => MappedLocalTime::Ambiguous(*first, *second),
                _ => MappedLocalTime::None,
            }
        }

        fn offset_from_utc_date(&self, utc: &NaiveDate) -> EasternOffset {
            match utc.and_hms_opt(12, 0, 0) {
                Some(noon) => self.offset_from_utc_datetime(&noon),
                None => offset(5),
            }
        }

        fn offset_from_utc_datetime(&self, utc: &NaiveDateTime) -> EasternOffset {
            if summer(utc) { offset(4) } else { offset(5) }
        }
    }

    pub fn fixed(minutes_east: i32) -> FixedOffset {
        FixedOffset::east_opt(minutes_east * 60).unwrap_or(Utc.fix())
    }
}

#[cfg(test)]
mod tests {
    use super::zones::{Eastern, fixed};
    use super::*;

    fn local(year: i32, month: u32, day: u32, hour: u32, minute: u32) -> i64 {
        Eastern
            .with_ymd_and_hms(year, month, day, hour, minute, 0)
            .earliest()
            .expect("a local time")
            .timestamp_millis()
    }

    fn groups(times: &[i64], now: i64) -> Vec<DayGroup<i64>> {
        day_groups_in(times.to_vec(), now, |at| Some(*at), &Eastern)
    }

    fn titles(groups: &[DayGroup<i64>]) -> Vec<String> {
        groups.iter().map(|group| group.title.clone()).collect()
    }

    fn items(groups: &[DayGroup<i64>]) -> Vec<Vec<i64>> {
        groups.iter().map(|group| group.items.clone()).collect()
    }

    #[test]
    fn days_split_at_local_midnight_with_today_and_yesterday_named() {
        let now = local(2026, 11, 15, 0, 5);
        let times = [
            local(2026, 11, 15, 0, 1),
            local(2026, 11, 14, 23, 59),
            local(2026, 11, 14, 0, 0),
            local(2026, 11, 13, 23, 59),
            local(2026, 11, 2, 12, 0),
        ];
        let found = groups(&times, now);
        assert_eq!(
            items(&found),
            vec![
                vec![times[0]],
                vec![times[1], times[2]],
                vec![times[3]],
                vec![times[4]]
            ]
        );
        assert_eq!(
            titles(&found),
            [
                "Today",
                "Yesterday",
                "Friday, November 13",
                "Monday, November 2"
            ]
        );
        assert!(groups(&[], now).is_empty());
    }

    #[test]
    fn days_and_their_items_come_newest_first_whatever_the_order() {
        let now = local(2026, 11, 15, 18, 0);
        let times = [
            local(2026, 11, 12, 9, 0),
            local(2026, 11, 15, 8, 0),
            local(2026, 11, 14, 12, 0),
            local(2026, 11, 15, 17, 0),
            local(2026, 11, 12, 21, 0),
        ];
        let found = groups(&times, now);
        assert_eq!(
            items(&found),
            vec![
                vec![times[3], times[1]],
                vec![times[2]],
                vec![times[4], times[0]]
            ]
        );
    }

    #[test]
    fn yesterday_crosses_month_and_year_ends_and_other_years_say_so() {
        let now = local(2027, 1, 1, 0, 5);
        let found = groups(
            &[
                local(2027, 1, 1, 0, 0),
                local(2026, 12, 31, 23, 59),
                local(2026, 12, 30, 12, 0),
                local(2024, 2, 29, 12, 0),
            ],
            now,
        );
        assert_eq!(
            titles(&found),
            [
                "Today",
                "Yesterday",
                "Wednesday, December 30, 2026",
                "Thursday, February 29, 2024"
            ]
        );
        let march = groups(&[local(2026, 2, 28, 22, 0)], local(2026, 3, 1, 1, 0));
        assert_eq!(titles(&march), ["Yesterday"]);
    }

    #[test]
    fn days_stay_whole_across_daylight_saving_changes() {
        let fall_back = groups(
            &[
                local(2026, 11, 1, 23, 30),
                local(2026, 11, 1, 0, 30),
                local(2026, 10, 31, 23, 30),
            ],
            local(2026, 11, 1, 23, 45),
        );
        assert_eq!(fall_back.len(), 2);
        assert_eq!(fall_back[0].items.len(), 2);
        assert_eq!(titles(&fall_back), ["Today", "Yesterday"]);
        let start = fall_back[0].start;
        assert_eq!(next_day_start_in(start, &Eastern) - start, 25 * 3_600_000);

        let spring_forward = groups(
            &[local(2026, 3, 8, 0, 10), local(2026, 3, 7, 23, 50)],
            local(2026, 3, 9, 0, 30),
        );
        assert_eq!(spring_forward.len(), 2);
        assert_eq!(spring_forward[0].title, "Yesterday");
        assert_ne!(spring_forward[1].title, "Yesterday");
        let short = spring_forward[0].start;
        assert_eq!(next_day_start_in(short, &Eastern) - short, 23 * 3_600_000);
    }

    #[test]
    fn days_follow_half_hour_and_45_minute_offsets() {
        let instant = chrono::Utc
            .with_ymd_and_hms(2026, 11, 14, 19, 0, 0)
            .single()
            .expect("a time")
            .timestamp_millis();
        let now = chrono::Utc
            .with_ymd_and_hms(2026, 11, 15, 10, 0, 0)
            .single()
            .expect("a time")
            .timestamp_millis();
        let title_in = |zone: chrono::FixedOffset| {
            day_groups_in(vec![instant], now, |at| Some(*at), &zone)[0]
                .title
                .clone()
        };
        assert_eq!(title_in(fixed(330)), "Today");
        assert_eq!(title_in(fixed(825)), "Today");
        assert_eq!(title_in(fixed(-480)), "Yesterday");
        assert_eq!(title_in(fixed(-300)), "Yesterday");
    }

    #[test]
    fn an_item_with_no_time_counts_as_now() {
        let now = local(2026, 11, 15, 12, 0);
        let found = day_groups_in(
            vec![None, Some(local(2026, 11, 1, 9, 0))],
            now,
            |at| *at,
            &Eastern,
        );
        assert_eq!(found[0].title, "Today");
        assert_eq!(found[0].items, [None]);
    }

    #[test]
    fn a_hundred_thousand_entries_all_land_in_a_day() {
        let now = local(2026, 11, 15, 18, 0);
        let times: Vec<i64> = (0..100_000).map(|index| now - index * 315_000).collect();
        let started = std::time::Instant::now();
        let found = day_groups_in(times, now, |at| Some(*at), &Eastern);
        assert_eq!(
            found.iter().map(|group| group.items.len()).sum::<usize>(),
            100_000
        );
        assert!((364..=366).contains(&found.len()), "{} days", found.len());
        assert!(started.elapsed() < std::time::Duration::from_secs(2));
    }

    #[test]
    fn calendar_days_ignore_the_hour() {
        assert_eq!(
            calendar_days_between(
                local(2026, 11, 10, 22, 0),
                local(2026, 11, 12, 8, 0),
                &Eastern
            ),
            2
        );
        assert_eq!(
            calendar_days_between(
                local(2026, 11, 10, 9, 0),
                local(2026, 11, 11, 20, 0),
                &Eastern
            ),
            1
        );
    }
}
