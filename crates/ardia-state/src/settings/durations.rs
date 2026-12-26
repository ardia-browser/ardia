use super::{SleepUnusedTabsAfter, UnloadProfilesAfter};

impl SleepUnusedTabsAfter {
    pub const fn minutes(self) -> Option<u64> {
        match self {
            SleepUnusedTabsAfter::Never => None,
            SleepUnusedTabsAfter::FiveMinutes => Some(5),
            SleepUnusedTabsAfter::FifteenMinutes => Some(15),
            SleepUnusedTabsAfter::ThirtyMinutes => Some(30),
            SleepUnusedTabsAfter::OneHour => Some(60),
            SleepUnusedTabsAfter::FourHours => Some(240),
            SleepUnusedTabsAfter::TwelveHours => Some(720),
            SleepUnusedTabsAfter::OneDay => Some(1440),
        }
    }
}

impl UnloadProfilesAfter {
    pub const fn minutes(self) -> Option<u32> {
        match self {
            UnloadProfilesAfter::Never => None,
            UnloadProfilesAfter::FiveMinutes => Some(5),
            UnloadProfilesAfter::FifteenMinutes => Some(15),
            UnloadProfilesAfter::OneHour => Some(60),
            UnloadProfilesAfter::TwoHours => Some(120),
        }
    }
}
