use std::fs::Metadata;
use std::time::{Duration, SystemTime};

pub const FILE_TIME_STEP: Duration = Duration::from_secs(2);

#[derive(Clone, Copy, Debug)]
pub struct AskedAt(SystemTime);

impl AskedAt {
    pub fn now() -> Self {
        let now = SystemTime::now();
        #[cfg(any(test, feature = "test-hooks"))]
        let now = now + ahead::by();
        Self(now)
    }

    pub fn sees_every_later_change_to(self, meta: &Metadata) -> bool {
        self.is_settled(newest_time(meta))
    }

    fn is_settled(self, newest: Option<SystemTime>) -> bool {
        newest.is_some_and(|newest| {
            self.0
                .duration_since(newest)
                .is_ok_and(|age| age >= FILE_TIME_STEP)
        })
    }
}

#[cfg(unix)]
fn newest_time(meta: &Metadata) -> Option<SystemTime> {
    use std::os::unix::fs::MetadataExt;
    let seconds = Duration::from_secs(u64::try_from(meta.ctime()).ok()?);
    let nanos = Duration::from_nanos(u64::try_from(meta.ctime_nsec()).ok()?);
    let changed = SystemTime::UNIX_EPOCH + seconds + nanos;
    Some(meta.modified().ok()?.max(changed))
}

#[cfg(not(unix))]
fn newest_time(meta: &Metadata) -> Option<SystemTime> {
    meta.modified().ok()
}

#[cfg(any(test, feature = "test-hooks"))]
pub mod ahead {
    use std::cell::Cell;
    use std::time::Duration;

    thread_local! {
        static BY: Cell<Duration> = const { Cell::new(Duration::ZERO) };
    }

    pub(super) fn by() -> Duration {
        BY.get()
    }

    pub fn during<T>(by: Duration, run: impl FnOnce() -> T) -> T {
        let before = BY.replace(by);
        let out = run();
        BY.set(before);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_settles_two_seconds_after_its_newest_time() {
        let newest = SystemTime::UNIX_EPOCH + Duration::new(1_000, 500);
        let settled = |after: Duration| AskedAt(newest + after).is_settled(Some(newest));
        assert!(settled(FILE_TIME_STEP));
        assert!(settled(FILE_TIME_STEP * 100));
        assert!(!settled(FILE_TIME_STEP - Duration::from_nanos(100)));
        assert!(!settled(Duration::ZERO));
        assert!(!AskedAt(SystemTime::UNIX_EPOCH).is_settled(Some(newest)));
        assert!(!AskedAt(newest).is_settled(None));
    }

    #[test]
    fn a_file_with_an_old_modified_time_that_just_changed_is_not_settled() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("file");
        std::fs::write(&path, "one").unwrap();
        let settled =
            || AskedAt::now().sees_every_later_change_to(&std::fs::metadata(&path).unwrap());
        assert!(!settled());
        assert!(ahead::during(FILE_TIME_STEP * 2, settled));
        let file = std::fs::File::options().write(true).open(&path).unwrap();
        file.set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(1_000))
            .unwrap();
        assert_eq!(settled(), cfg!(not(unix)), "its change time is new");
    }
}
