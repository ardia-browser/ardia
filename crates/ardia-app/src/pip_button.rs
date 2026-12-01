use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{LazyLock, Mutex};

use ardia_engine::{EngineEvent, EngineTabId, PageMessage};

use crate::coordinator::AppCoordinator;

pub const SUBFRAMES_KEPT_PER_TAB: usize = 64;
pub const PAGE_CALL: &str = "pipButton";
pub const PRESS_MESSAGE: &str = "pipButtonPress";
pub const PRESS_COUNT: &str = "pip_button_presses";

static ENABLED: AtomicBool = AtomicBool::new(false);

pub fn set_enabled(on: bool) -> bool {
    ENABLED.swap(on, Ordering::Relaxed) != on
}

pub fn enabled() -> bool {
    ENABLED.load(Ordering::Relaxed)
}

pub fn page_call_json(on: bool) -> &'static str {
    if on { "true" } else { "false" }
}

#[derive(Debug, Default)]
pub struct ScriptFrames {
    subframes: HashMap<EngineTabId, HashSet<String>>,
}

impl ScriptFrames {
    pub fn note_hello(&mut self, tab: EngineTabId, message: &PageMessage) {
        if message.main_frame {
            self.subframes.remove(&tab);
            return;
        }
        if message.frame_id.is_empty() {
            return;
        }
        let frames = self.subframes.entry(tab).or_default();
        if frames.len() < SUBFRAMES_KEPT_PER_TAB {
            frames.insert(message.frame_id.clone());
        }
    }

    pub fn forget(&mut self, tab: EngineTabId) {
        self.subframes.remove(&tab);
    }

    pub fn subframes(&self, tab: EngineTabId) -> Vec<String> {
        self.subframes
            .get(&tab)
            .map(|frames| frames.iter().cloned().collect())
            .unwrap_or_default()
    }
}

pub static FRAMES: LazyLock<Mutex<ScriptFrames>> =
    LazyLock::new(|| Mutex::new(ScriptFrames::default()));

pub fn forget_ended(event: &EngineEvent) {
    if let EngineEvent::TabRemoved { tab, .. }
    | EngineEvent::RendererGone { tab, .. }
    | EngineEvent::TabWillClose { tab } = event
        && let Ok(mut frames) = FRAMES.lock()
    {
        frames.forget(*tab);
    }
}

pub fn counts_press(message: &PageMessage, on: bool) -> bool {
    on && message.kind == PRESS_MESSAGE
}

impl AppCoordinator {
    pub(crate) fn pip_button_page_message(&self, tab: EngineTabId, message: &PageMessage) -> bool {
        match message.kind.as_str() {
            "hello" => {
                if let Ok(mut frames) = FRAMES.lock() {
                    frames.note_hello(tab, message);
                }
                if enabled() {
                    let subframes = if message.main_frame {
                        Vec::new()
                    } else {
                        vec![message.frame_id.clone()]
                    };
                    self.send_pip_button(tab, subframes, message.main_frame, true);
                }
                false
            }
            PRESS_MESSAGE => {
                if counts_press(message, enabled()) {
                    ardia_telemetry::counts::count(PRESS_COUNT);
                }
                true
            }
            _ => false,
        }
    }

    pub(crate) fn apply_pip_button(&self, on: bool) {
        if !set_enabled(on) {
            return;
        }
        log::info!(
            "Picture in Picture button on videos is {}",
            if on { "on" } else { "off" }
        );
        let tabs: Vec<EngineTabId> = self
            .bridge
            .lock()
            .tabs
            .iter()
            .map(|(_, tab)| *tab)
            .collect();
        for tab in tabs {
            let subframes = FRAMES
                .lock()
                .map(|frames| frames.subframes(tab))
                .unwrap_or_default();
            self.send_pip_button(tab, subframes, true, on);
        }
    }

    fn send_pip_button(&self, tab: EngineTabId, subframes: Vec<String>, main: bool, on: bool) {
        let Some(engine) = self.engine() else {
            return;
        };
        let json = page_call_json(on);
        if main && let Err(problem) = engine.call_page(tab, PAGE_CALL, json) {
            log::debug!("the Picture in Picture button setting didn't reach the page: {problem}");
        }
        for frame in subframes {
            if let Err(problem) = engine.call_frame(tab, &frame, PAGE_CALL, json) {
                log::debug!(
                    "the Picture in Picture button setting didn't reach frame {frame:?}: {problem}"
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn message(kind: &str, frame: &str, main: bool) -> PageMessage {
        PageMessage {
            kind: kind.into(),
            json: "{}".into(),
            frame_id: frame.into(),
            main_frame: main,
            origin: None,
        }
    }

    fn tab(raw: u64) -> EngineTabId {
        EngineTabId::from_raw(raw).expect("tab")
    }

    #[test]
    fn subframes_that_said_hello_are_kept_until_the_main_frame_loads_a_new_page() {
        let mut frames = ScriptFrames::default();
        frames.note_hello(tab(1), &message("hello", "main", true));
        frames.note_hello(tab(1), &message("hello", "f1", false));
        frames.note_hello(tab(1), &message("hello", "f2", false));
        frames.note_hello(tab(2), &message("hello", "g1", false));
        let mut kept = frames.subframes(tab(1));
        kept.sort();
        assert_eq!(kept, ["f1", "f2"]);
        frames.note_hello(tab(1), &message("hello", "main", true));
        assert!(frames.subframes(tab(1)).is_empty());
        assert_eq!(frames.subframes(tab(2)), ["g1"]);
    }

    #[test]
    fn a_tab_keeps_a_bounded_number_of_subframes_and_ignores_ones_without_an_id() {
        let mut frames = ScriptFrames::default();
        frames.note_hello(tab(1), &message("hello", "", false));
        assert!(frames.subframes(tab(1)).is_empty());
        for n in 0..SUBFRAMES_KEPT_PER_TAB * 3 {
            frames.note_hello(tab(1), &message("hello", &format!("f{n}"), false));
        }
        assert_eq!(frames.subframes(tab(1)).len(), SUBFRAMES_KEPT_PER_TAB);
    }

    #[test]
    fn an_ended_tab_forgets_its_frames() {
        let mut frames = ScriptFrames::default();
        frames.note_hello(tab(3), &message("hello", "f", false));
        frames.forget(tab(3));
        assert!(frames.subframes(tab(3)).is_empty());
    }

    #[test]
    fn a_press_counts_only_while_the_setting_is_on() {
        assert!(counts_press(&message(PRESS_MESSAGE, "main", true), true));
        assert!(!counts_press(&message(PRESS_MESSAGE, "main", true), false));
        assert!(!counts_press(&message("hello", "main", true), true));
    }

    #[test]
    fn the_page_call_carries_a_plain_boolean() {
        assert_eq!(page_call_json(true), "true");
        assert_eq!(page_call_json(false), "false");
    }
}
