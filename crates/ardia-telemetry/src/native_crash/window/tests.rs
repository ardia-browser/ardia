use serde_json::{Map, Value, json};

use super::*;
use crate::choice::{Saved, new_identity};

#[derive(Clone, Copy, Debug)]
enum Step {
    TurnOn,
    TurnOff,
    ResetId,
    Crash,
    WriteReport,
    ReadReports,
    SaveProgress,
}

const STEPS: [Step; 7] = [
    Step::TurnOn,
    Step::TurnOff,
    Step::ResetId,
    Step::Crash,
    Step::WriteReport,
    Step::ReadReports,
    Step::SaveProgress,
];
const DEPTH: usize = 6;

#[derive(Clone, Debug)]
struct Crashed {
    at: i64,
    written: Option<i64>,
    period: Option<u32>,
    sent: bool,
}

#[derive(Clone)]
struct World {
    now: i64,
    saved: Saved,
    period: u32,
    crashes: Vec<Crashed>,
    progress: Option<i64>,
    taken: Vec<Step>,
}

impl World {
    fn new(sharing: bool) -> Self {
        let doc = json!({"sharing": sharing, "installId": "id-0", "epoch": "period-0",
            "decidedAt": 1, "crashCursor": 1, "crashesSince": 1});
        Self {
            now: 100,
            saved: Saved::from_doc(doc.as_object().cloned().unwrap_or_default()),
            period: 0,
            crashes: Vec::new(),
            progress: None,
            taken: Vec::new(),
        }
    }

    fn save(&mut self, patch: Map<String, Value>) {
        if self.saved.apply_at(patch, self.now) {
            self.period += 1;
        }
    }

    fn read_reports(&mut self) {
        let window = Window::read(|field| self.saved.number(field)).expect("a saved start");
        let mut latest = window.written_after;
        for crash in &mut self.crashes {
            let Some(written) = crash.written else {
                continue;
            };
            let report = Report {
                time: crash.at as f64,
                file_time: written as f64,
                ..Report::default()
            };
            if !window.takes(&report) {
                continue;
            }
            latest = latest.max(written);
            if self.saved.sharing() {
                assert_eq!(
                    crash.period,
                    Some(self.period),
                    "sent a crash of another period after {:?}",
                    self.taken
                );
                assert!(!crash.sent, "sent twice after {:?}", self.taken);
                crash.sent = true;
            }
        }
        self.progress = Some(latest);
    }

    fn save_progress(&mut self) {
        if let Some(latest) = self.progress.take() {
            self.save(Map::from_iter([(CRASH_CURSOR.to_owned(), json!(latest))]));
        }
    }

    fn take(&mut self, step: Step) {
        self.now += 10;
        self.taken.push(step);
        match step {
            Step::TurnOn | Step::TurnOff => {
                let on = matches!(step, Step::TurnOn);
                self.save(Map::from_iter([("sharing".to_owned(), json!(on))]));
            }
            Step::ResetId => {
                let id = format!("id-{}", self.now);
                let patch = new_identity(&self.saved, &id, "session");
                self.save(patch);
            }
            Step::Crash => self.crashes.push(Crashed {
                at: self.now,
                written: None,
                period: self.saved.sharing().then_some(self.period),
                sent: false,
            }),
            Step::WriteReport => {
                let waiting = self.crashes.iter_mut().find(|c| c.written.is_none());
                if let Some(crash) = waiting {
                    crash.written = Some(self.now);
                }
            }
            Step::ReadReports if self.progress.is_none() => self.read_reports(),
            Step::ReadReports => {}
            Step::SaveProgress => self.save_progress(),
        }
    }

    fn settle(mut self) {
        self.now += 10;
        self.save_progress();
        self.read_reports();
        let missed = self.crashes.iter().find(|crash| {
            crash.written.is_some() && crash.period == Some(self.period) && !crash.sent
        });
        if self.saved.sharing() {
            assert!(missed.is_none(), "lost {missed:?} after {:?}", self.taken);
        }
    }
}

fn explore(world: &World, left: usize) -> usize {
    world.clone().settle();
    if left == 0 {
        return 1;
    }
    STEPS
        .into_iter()
        .map(|step| {
            let mut next = world.clone();
            next.take(step);
            explore(&next, left - 1)
        })
        .sum()
}

#[test]
fn every_order_of_steps_sends_each_crash_of_this_period_once_and_no_other() {
    for sharing in [false, true] {
        let orders = explore(&World::new(sharing), DEPTH);
        assert_eq!(orders, STEPS.len().pow(DEPTH as u32));
    }
}

#[test]
fn a_choice_saved_before_the_start_was_kept_counts_from_when_it_was_made() {
    let read = |doc: Value| Window::read(|field| doc[field].as_i64());
    assert_eq!(read(json!({"decidedAt": 5})), None);
    let window = |written_after, crashed_after| {
        Some(Window {
            written_after,
            crashed_after,
        })
    };
    assert_eq!(read(json!({"crashCursor": 9})), window(9, 0));
    let older = json!({"crashCursor": 9, "decidedAt": 5});
    assert_eq!(read(older), window(9, 5));
    let newer = json!({"crashCursor": 9, "decidedAt": 5, "crashesSince": 7});
    assert_eq!(read(newer), window(9, 7));
}
