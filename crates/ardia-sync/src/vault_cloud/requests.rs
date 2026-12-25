use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use parking_lot::Mutex;

const FIRST_PAUSE: Duration = Duration::from_millis(crate::CYCLE_MS);
const LONGEST_PAUSE: Duration = Duration::from_secs(2 * 60);

struct Request {
    at: Instant,
    pause: Duration,
}

#[derive(Default)]
struct Asked {
    files: HashMap<PathBuf, Request>,
    cleaned: Option<Instant>,
}

#[derive(Default)]
pub(crate) struct Requests(Mutex<Asked>);

impl Requests {
    pub(crate) fn ask(&self, path: &Path, now: Instant, start: impl FnOnce() -> bool) {
        let since = |at: Instant| now.saturating_duration_since(at);
        let pause = match self.0.lock().files.get(path) {
            Some(known) if since(known.at) < known.pause => return,
            Some(known) => (known.pause * 2).min(LONGEST_PAUSE),
            None => FIRST_PAUSE,
        };
        if !start() {
            return;
        }
        let mut asked = self.0.lock();
        if asked.cleaned.is_none_or(|at| since(at) >= LONGEST_PAUSE) {
            asked
                .files
                .retain(|_, file| since(file.at) < LONGEST_PAUSE * 2);
            asked.cleaned = Some(now);
        }
        asked
            .files
            .insert(path.to_path_buf(), Request { at: now, pause });
    }

    pub(crate) fn arrived(&self, path: &Path) {
        self.0.lock().files.remove(path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Cloud {
        requests: Requests,
        start: Instant,
        accepts: bool,
        asked: usize,
    }

    impl Cloud {
        fn new() -> Cloud {
            Cloud {
                requests: Requests::default(),
                start: Instant::now(),
                accepts: true,
                asked: 0,
            }
        }

        fn round(&mut self, name: &str, after: Duration) -> usize {
            let before = self.asked;
            self.requests.ask(Path::new(name), self.start + after, || {
                self.asked += 1;
                self.accepts
            });
            self.asked - before
        }
    }

    const ROUND: Duration = FIRST_PAUSE;

    #[test]
    fn a_waiting_file_is_asked_for_less_and_less_often() {
        let mut cloud = Cloud::new();
        let asked: Vec<u32> = (0..=40)
            .filter(|round| cloud.round("a", ROUND * *round) == 1)
            .collect();
        assert_eq!(asked, [0, 1, 3, 7, 15, 23, 31, 39]);
        assert_eq!(cloud.round("b", ROUND * 40), 1, "each file on its own");
        assert_eq!(cloud.round("b", ROUND * 41), 1, "each file on its own");
    }

    #[test]
    fn a_request_the_system_refused_is_made_again_in_the_next_round() {
        let mut cloud = Cloud::new();
        cloud.accepts = false;
        for round in 0..10 {
            assert_eq!(cloud.round("a", ROUND * round), 1);
        }
    }

    #[test]
    fn a_file_that_arrived_and_went_away_again_is_asked_for_at_once() {
        let mut cloud = Cloud::new();
        for round in 0..8 {
            cloud.round("a", ROUND * round);
        }
        assert_eq!(cloud.round("a", ROUND * 8), 0);
        cloud.requests.arrived(Path::new("a"));
        assert_eq!(cloud.round("a", ROUND * 9), 1);
        assert_eq!(cloud.round("a", ROUND * 10), 1);
    }

    #[test]
    fn requests_for_files_that_are_gone_are_forgotten() {
        let mut cloud = Cloud::new();
        for n in 0..1_000 {
            cloud.round(&format!("gone {n}"), Duration::ZERO);
        }
        cloud.round("a", LONGEST_PAUSE * 2);
        assert_eq!(cloud.requests.0.lock().files.len(), 1);
    }
}
