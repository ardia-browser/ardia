use ardia_engine::{PageMessage, Services, TabCommand};
use ardia_state::TabId;
use serde_json::Value;

use super::autoplay_blocked;
use crate::coordinator::AppCoordinator;

fn url_origin(url: &str) -> String {
    url::Url::parse(url)
        .ok()
        .map(|u| u.origin().ascii_serialization())
        .filter(|o| o != "null")
        .unwrap_or_default()
}

impl AppCoordinator {
    pub(super) fn answer_autoplay(&self, tab: &TabId, message: &PageMessage, restored: bool) {
        let state = self.store.snapshot();
        let Some(listed) = state.tab(tab.as_str()) else {
            return;
        };
        let origin = message
            .origin
            .clone()
            .filter(|origin| message.main_frame && !origin.is_empty())
            .unwrap_or_else(|| url_origin(&listed.url));
        if !origin.starts_with("http") {
            return;
        }
        let (Some(engine), Some(dir)) =
            (self.engine(), self.service_profile_dir(&listed.profile_id))
        else {
            return;
        };
        let everywhere = state.settings.block_autoplay_everywhere;
        let reply = Services::new(engine.as_ref(), &dir)
            .sites()
            .settings(&origin);
        let me = self.weak();
        let tab = tab.clone();
        let frame = message.frame_id.clone();
        self.spawn(async move {
            let settings = match reply.await {
                Ok(value) => value,
                Err(problem) => {
                    log::debug!("autoplay settings didn't load: {problem}");
                    if restored {
                        return;
                    }
                    Value::Null
                }
            };
            let blocked = autoplay_blocked(&settings, everywhere);
            if !blocked && !restored {
                return;
            }
            if let Some(me) = me.upgrade() {
                if restored {
                    me.send_page_autoplay(&tab, &frame, blocked);
                } else {
                    me.send_page_config(&tab, &frame);
                }
            }
        });
    }

    fn send_page_call(&self, tab: &TabId, frame: &str, kind: &str, json: String) {
        let (Some(engine_tab), Some(engine)) = (self.engine_tab(tab), self.engine()) else {
            return;
        };
        let command = if frame.is_empty() {
            TabCommand::CallPage {
                kind: kind.into(),
                json,
            }
        } else {
            TabCommand::CallFrame {
                frame: frame.into(),
                kind: kind.into(),
                json,
            }
        };
        if let Err(problem) = engine.tab_command(engine_tab, command) {
            log::debug!("{tab} didn't take the page {kind}: {problem}");
        }
    }

    fn send_page_autoplay(&self, tab: &TabId, frame: &str, blocked: bool) {
        let json = serde_json::json!({ "blocked": blocked }).to_string();
        self.send_page_call(tab, frame, "autoplay", json);
    }

    fn send_page_config(&self, tab: &TabId, frame: &str) {
        let state = self.store.snapshot();
        let peek: Value =
            serde_json::from_str(&crate::peek_links::peek_config(&state, tab)).unwrap_or_default();
        let json = serde_json::json!({
            "blockAutoplay": true,
            "displayMediaPicker": true,
            "peek": peek.get("modifier"),
            "split": peek.get("split"),
            "peekTrace": peek.get("trace"),
            "peekOtherSites": peek.get("otherSites"),
        })
        .to_string();
        self.send_page_call(tab, frame, "config", json);
    }
}
