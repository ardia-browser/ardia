use super::*;

impl AppCoordinator {
    pub(super) fn call_engine_frame(
        &self,
        engine_tab: EngineTabId,
        frame: &str,
        kind: &str,
        json: String,
    ) {
        let Some(engine) = self.engine() else {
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
            log::debug!("{engine_tab} didn't take {kind}: {problem}");
        }
    }

    pub(super) fn acknowledge_display_request(
        &self,
        tab: &TabId,
        popup: Option<EngineTabId>,
        message: &PageMessage,
        page_id: u32,
    ) {
        if let Some(page) = popup.or_else(|| self.engine_tab(tab)) {
            self.call_engine_frame(
                page,
                &message.frame_id,
                "displayMediaSeen",
                json!({ "id": page_id }).to_string(),
            );
        }
    }

    pub(super) fn answer_native_display_page(&self, page: EngineTabId, frame: &str, page_id: u32) {
        self.call_engine_frame(
            page,
            frame,
            "displayMedia",
            json!({ "id": page_id, "native": true }).to_string(),
        );
    }

    pub(super) fn cancel_display_request(
        &self,
        tab: Option<&TabId>,
        popup: Option<EngineTabId>,
        message: &PageMessage,
    ) {
        let Some(page_id) = message.data().as_ref().and_then(display_id) else {
            return;
        };
        let dropped = self.take_requests(|shown, held| {
            held.popup == popup
                && (popup.is_some() || tab == Some(shown))
                && held.frame == message.frame_id
                && held.page_id == page_id
        });
        if !dropped.is_empty() {
            self.signal.emit(HostTopics::PAGE);
        }
    }
}
