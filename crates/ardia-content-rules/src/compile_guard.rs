use std::path::Path;

use serde::{Deserialize, Serialize};

pub const MARKER_FILE: &str = "compiling.json";
pub const MOST_UNFINISHED_ATTEMPTS: u32 = 2;
pub const GAVE_UP: &str = "WebKit content rules stopped compiling after the last attempts quit Ardia. Turn off some filter lists to try again.";

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompileMarker {
    pub key: String,
    pub attempts: u32,
}

pub fn next_attempt(earlier: Option<&CompileMarker>, key: &str) -> Option<CompileMarker> {
    let attempts = earlier
        .filter(|marker| marker.key == key)
        .map_or(0, |marker| marker.attempts);
    (attempts < MOST_UNFINISHED_ATTEMPTS).then(|| CompileMarker {
        key: key.to_owned(),
        attempts: attempts + 1,
    })
}

#[derive(Debug, PartialEq, Eq)]
pub enum Start {
    Mark(CompileMarker),
    Marked,
    GiveUp,
}

#[derive(Debug, Default)]
pub struct Guard {
    earlier: Option<CompileMarker>,
    compiling: Option<String>,
}

impl Guard {
    pub fn new(earlier: Option<CompileMarker>) -> Self {
        Self {
            earlier,
            compiling: None,
        }
    }

    pub fn start(&mut self, key: &str) -> Start {
        if self.compiling(key) {
            return Start::Marked;
        }
        let Some(attempt) = next_attempt(self.earlier.as_ref(), key) else {
            return Start::GiveUp;
        };
        self.earlier = Some(attempt.clone());
        self.compiling = Some(key.to_owned());
        Start::Mark(attempt)
    }

    pub fn compiling(&self, key: &str) -> bool {
        self.compiling.as_deref() == Some(key)
    }

    pub fn finished(&mut self, key: &str) {
        self.compiling.take_if(|compiling| compiling == key);
        self.earlier.take_if(|earlier| earlier.key == key);
    }
}

pub fn read(base: &Path) -> Option<CompileMarker> {
    std::fs::read(base.join(MARKER_FILE))
        .ok()
        .and_then(|data| serde_json::from_slice(&data).ok())
}

pub fn write(base: &Path, marker: &CompileMarker) {
    let Ok(data) = serde_json::to_vec(marker) else {
        return;
    };
    let _ = std::fs::create_dir_all(base);
    let partial = base.join(".compiling.json.partial");
    if std::fs::write(&partial, data).is_ok()
        && std::fs::rename(&partial, base.join(MARKER_FILE)).is_err()
    {
        let _ = std::fs::remove_file(&partial);
    }
}

pub fn clear(base: &Path, key: &str) {
    if read(base).is_some_and(|marker| marker.key == key) {
        let _ = std::fs::remove_file(base.join(MARKER_FILE));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fresh_key_gets_its_first_attempt() {
        let first = next_attempt(None, "k").expect("first attempt");
        assert_eq!(first.attempts, 1);
        let other = CompileMarker {
            key: "old".into(),
            attempts: MOST_UNFINISHED_ATTEMPTS,
        };
        assert_eq!(next_attempt(Some(&other), "k"), Some(first));
    }

    #[test]
    fn a_key_that_kept_quitting_mid_compile_is_not_compiled_again() {
        let first = next_attempt(None, "k").expect("first attempt");
        let second = next_attempt(Some(&first), "k").expect("one retry");
        assert_eq!(second.attempts, 2);
        assert_eq!(next_attempt(Some(&second), "k"), None);
    }

    #[test]
    fn one_run_marks_a_key_once_however_many_lists_it_compiles() {
        let first = next_attempt(None, "k").expect("first attempt");
        let mut guard = Guard::default();
        assert_eq!(guard.start("k"), Start::Mark(first.clone()));
        assert_eq!(guard.start("k"), Start::Marked);
        assert!(guard.compiling("k") && !guard.compiling("other"));
        let mut relaunched = Guard::new(Some(first));
        assert!(!relaunched.compiling("k"));
        assert!(matches!(relaunched.start("k"), Start::Mark(again) if again.attempts == 2));
    }

    #[test]
    fn a_key_that_kept_crashing_stays_given_up_until_it_compiles() {
        let crashed = CompileMarker {
            key: "k".into(),
            attempts: MOST_UNFINISHED_ATTEMPTS,
        };
        let mut guard = Guard::new(Some(crashed));
        assert_eq!(guard.start("k"), Start::GiveUp);
        assert_eq!(guard.start("k"), Start::GiveUp);
        guard.finished("other");
        assert_eq!(guard.start("k"), Start::GiveUp);
        guard.finished("k");
        assert!(matches!(guard.start("k"), Start::Mark(fresh) if fresh.attempts == 1));
    }

    #[test]
    fn markers_survive_a_relaunch_and_clear_only_for_their_key() {
        let dir = tempfile::tempdir().expect("temp dir");
        assert_eq!(read(dir.path()), None);
        let marker = next_attempt(None, "k").expect("first attempt");
        write(dir.path(), &marker);
        assert_eq!(read(dir.path()), Some(marker.clone()));
        clear(dir.path(), "other");
        assert_eq!(read(dir.path()), Some(marker));
        clear(dir.path(), "k");
        assert_eq!(read(dir.path()), None);
    }
}
