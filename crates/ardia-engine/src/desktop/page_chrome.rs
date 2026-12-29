use super::{DesktopEngine, DesktopState, DesktopTab, DesktopTransport};
use crate::events::EngineEvent;
use crate::reply::Reply;
use crate::types::EngineTabId;
use serde_json::{Value, json};

impl DesktopState {
    pub(super) fn note_dev_tools(&mut self, tab: EngineTabId, open: bool) {
        if let Some(entry) = self.tabs.get_mut(&tab) {
            entry.info.has_dev_tools = open;
        }
    }
}

impl DesktopTab {
    pub(super) fn favicon_changed(&mut self, tab: EngineTabId, url: String) -> EngineEvent {
        let url = Some(url).filter(|url| !url.is_empty());
        self.info.favicon_url = url.clone();
        EngineEvent::FaviconChanged { tab, url }
    }
}

const PAGE_DRAG_LISTENERS: &str = include_str!("../page_drag_listeners.js");
const PAGE_DRAG_DEADLINE: std::time::Duration = std::time::Duration::from_millis(500);

impl<T: DesktopTransport> DesktopEngine<T> {
    pub(super) fn page_drag_hit(&self, tab: EngineTabId, code: &str) -> Reply<bool> {
        use crate::wire_engine::{WireTarget::Tab, WireTransport, decode_devtools_result};
        let expression = PAGE_DRAG_LISTENERS.replace("__HIT__", code.trim());
        self.wire_async(
            Tab(tab),
            json!({
                "op": "devToolsCall",
                "method": "Runtime.evaluate",
                "params": {
                    "expression": expression,
                    "includeCommandLineAPI": true,
                    "returnByValue": true,
                    "silent": true,
                },
                "timeoutSeconds": PAGE_DRAG_DEADLINE.as_secs_f64(),
            }),
            |answer| {
                let answer = decode_devtools_result(answer, true)?;
                Ok(answer.pointer("/result/value").and_then(Value::as_bool) == Some(true))
            },
        )
    }
}
