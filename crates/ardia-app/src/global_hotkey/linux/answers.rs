use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Mutex;

use ardia_state::persistence::DataDir;
use serde::{Deserialize, Serialize};

const FILE: &str = "desktop-shortcut-answers.json";
const MAX_BYTES: usize = 4096;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Answer {
    pub trigger: String,
    pub allowed: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Bind,
    WaitForWindow,
    LeaveOff,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Start {
    Asks,
    Quiet,
    ChangedByPerson,
}

impl Start {
    pub fn of(picked: bool, asks: bool) -> Self {
        match (picked, asks) {
            (true, _) => Start::ChangedByPerson,
            (false, true) => Start::Asks,
            (false, false) => Start::Quiet,
        }
    }
}

pub fn step(answer: Option<&Answer>, trigger: &str, has_window: bool, start: Start) -> Step {
    let answer = answer
        .filter(|answer| answer.trigger == trigger)
        .map(|answer| answer.allowed);
    match (start, answer) {
        (Start::Quiet, None | Some(false)) | (Start::Asks, Some(false)) => Step::LeaveOff,
        _ if has_window => Step::Bind,
        _ => Step::WaitForWindow,
    }
}

#[derive(Default)]
pub struct Answers {
    data: Option<DataDir>,
    known: Mutex<BTreeMap<String, Answer>>,
}

impl Answers {
    pub fn read(root: Option<PathBuf>) -> Self {
        let data = root.map(DataDir::new);
        let known = data
            .as_ref()
            .and_then(|data| data.read(FILE, MAX_BYTES).ok().flatten())
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        Answers {
            data,
            known: Mutex::new(known),
        }
    }

    pub fn get(&self, shortcut: &str) -> Option<Answer> {
        let known = self.known.lock().unwrap_or_else(|e| e.into_inner());
        known.get(shortcut).cloned()
    }

    pub fn remember(&self, shortcut: &str, answer: Answer) {
        let mut known = self.known.lock().unwrap_or_else(|e| e.into_inner());
        if known.get(shortcut) == Some(&answer) {
            return;
        }
        known.insert(shortcut.to_owned(), answer);
        let Some(data) = &self.data else {
            return;
        };
        let written = serde_json::to_vec(&*known)
            .map_err(|problem| problem.to_string())
            .and_then(|bytes| {
                data.write_atomic(FILE, &bytes)
                    .map_err(|problem| format!("{problem:?}"))
            });
        if let Err(problem) = written {
            log::warn!("the desktop's answer about a shortcut wasn't saved: {problem}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Answer, Answers, Start, Step, step};

    fn answer(trigger: &str, allowed: bool) -> Answer {
        Answer {
            trigger: trigger.to_owned(),
            allowed,
        }
    }

    #[test]
    fn the_desktop_is_asked_once_per_key_and_never_before_a_window_is_there() {
        let yes = answer("ALT+a", true);
        let no = answer("ALT+a", false);
        let cases = [
            (Start::Asks, None, "ALT+a", true),
            (Start::Asks, Some(&yes), "ALT+a", true),
            (Start::Asks, Some(&no), "ALT+a", false),
            (Start::Asks, Some(&no), "ALT+b", true),
            (Start::Quiet, None, "ALT+a", false),
            (Start::Quiet, Some(&yes), "ALT+a", true),
            (Start::Quiet, Some(&yes), "ALT+b", false),
            (Start::Quiet, Some(&no), "ALT+a", false),
            (Start::ChangedByPerson, None, "ALT+a", true),
            (Start::ChangedByPerson, Some(&yes), "ALT+a", true),
            (Start::ChangedByPerson, Some(&no), "ALT+a", true),
        ];
        for (start, known, key, goes_on) in cases {
            let expected = |step| if goes_on { step } else { Step::LeaveOff };
            assert_eq!(step(known, key, true, start), expected(Step::Bind));
            assert_eq!(
                step(known, key, false, start),
                expected(Step::WaitForWindow),
                "{start:?}, {known:?}, {key}"
            );
        }
    }

    #[test]
    fn only_a_choice_in_settings_asks_again_after_a_no() {
        let no = answer("ALT+a", false);
        for asks in [false, true] {
            let by_itself = step(Some(&no), "ALT+a", true, Start::of(false, asks));
            assert_eq!(by_itself, Step::LeaveOff);
            let picked = step(Some(&no), "ALT+a", true, Start::of(true, asks));
            assert_eq!(picked, Step::Bind);
        }
    }

    #[test]
    fn answers_survive_a_restart_and_a_new_key_replaces_the_old_answer() {
        let dir = tempfile::tempdir().expect("a folder");
        let open = || Answers::read(Some(dir.path().to_path_buf()));
        open().remember("search", answer("ALT+a", false));
        assert_eq!(open().get("search"), Some(answer("ALT+a", false)));
        assert_eq!(open().get("little"), None);
        open().remember("search", answer("ALT+b", true));
        assert_eq!(open().get("search"), Some(answer("ALT+b", true)));
    }
}
