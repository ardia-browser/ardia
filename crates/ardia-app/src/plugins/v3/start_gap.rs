use std::sync::Arc;

use parking_lot::Mutex;
use serde_json::Value;

use crate::ipc::ControlError;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StartGap {
    Loading,
    Off,
}

impl StartGap {
    pub fn word(self) -> &'static str {
        match self {
            Self::Loading => "loading",
            Self::Off => "off",
        }
    }

    pub fn explain(gap: Option<Self>, params: &Value, problem: ControlError) -> ControlError {
        let (Some(gap), "unknown_command", Some(command)) =
            (gap, problem.code, params["command"].as_str())
        else {
            return problem;
        };
        match gap {
            Self::Loading => ControlError::new(
                "plugins_loading",
                format!(
                    "There's no command {command} yet: plugins are still loading. Try again shortly."
                ),
            ),
            Self::Off => ControlError::new(
                "plugins_off",
                format!(
                    "There's no command {command}: some plugins couldn't start and stay off until the next launch."
                ),
            ),
        }
    }
}

type Shared = Arc<Mutex<Option<StartGap>>>;

#[derive(Default)]
pub struct PluginStart(Mutex<Shared>);

impl PluginStart {
    pub fn begin(&self) -> StartTicket {
        let fresh = Arc::new(Mutex::new(Some(StartGap::Loading)));
        *self.0.lock() = Arc::clone(&fresh);
        StartTicket(fresh)
    }

    pub fn gap(&self) -> Option<StartGap> {
        *self.0.lock().lock()
    }
}

#[derive(Default)]
pub struct StartTicket(Shared);

impl StartTicket {
    pub fn finish(self) {
        *self.0.lock() = None;
    }
}

impl Drop for StartTicket {
    fn drop(&mut self) {
        let mut gap = self.0.lock();
        if gap.is_some() {
            *gap = Some(StartGap::Off);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_latest_start_decides_and_an_unfinished_one_turns_plugins_off() {
        let end = |ticket: StartTicket, finishes: bool| {
            if finishes {
                ticket.finish();
            }
        };
        for case in 0..8 {
            let [older_finishes, newer_finishes, older_first] = [1, 2, 4].map(|bit| case & bit > 0);
            let start = PluginStart::default();
            assert_eq!(start.gap(), None);
            let older = start.begin();
            let newer = start.begin();
            let settled = (!newer_finishes).then_some(StartGap::Off);
            if older_first {
                end(older, older_finishes);
                assert_eq!(start.gap(), Some(StartGap::Loading));
                end(newer, newer_finishes);
            } else {
                end(newer, newer_finishes);
                assert_eq!(start.gap(), settled);
                end(older, older_finishes);
            }
            assert_eq!(start.gap(), settled);
        }
    }
}
