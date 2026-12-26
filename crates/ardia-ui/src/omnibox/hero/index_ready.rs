use super::{BrowserWindowView, Context, PanelMsg, Window};
use crate::omnibox::{CommandPanel, IndexReady, TextInput};
use crate::primitives::text_input::Edit;

impl CommandPanel {
    pub(super) fn note_own_edit(&mut self, before: &str, edit: Edit) {
        let was_own = before.is_empty() || self.own_text.as_deref() == Some(before);
        let own_before = if was_own { before.chars().count() } else { 0 };
        let own = self.typed.chars().count() <= own_before + edit.inserted;
        self.own_text = own.then(|| self.typed.clone());
    }

    fn own_address(&self) -> Option<&str> {
        self.own_text
            .as_deref()
            .filter(|own| *own == self.typed && *own != self.initial_text)
    }
}

impl BrowserWindowView {
    pub(super) fn track_suggestions(&self) {
        if self.panel.is_hero()
            && let Some(tab) = &self.panel.hero_tab
            && !self.panel.result.items.is_empty()
        {
            ardia_telemetry::journeys::suggestions(tab.as_str(), ardia_telemetry::ids::now_ms());
        }
    }

    pub(super) fn typed_file(&self, url: &str) -> Option<String> {
        use ardia_state::omnibox::{local_file::is_local_file_url, url::resolve_input};
        let engine = self.state.default_search_engine();
        let address = resolve_input(url, &engine.url);
        let typed = resolve_input(self.panel.own_address()?, &engine.url);
        (is_local_file_url(&address) && typed == address).then_some(address)
    }

    pub(super) fn note_typed_redirect_chosen(&self, url: &str) {
        let Some(profile) = self
            .state
            .window(self.window_id.as_str())
            .map(|w| w.profile_id.clone())
        else {
            return;
        };
        let engine = self.state.engine_profile(&profile);
        if !self.state.suggestion_redirects(&profile).is_empty()
            && self.state.typed_redirects.has(&engine, url)
        {
            ardia_telemetry::counts::count("command_bar_typed_redirects_chosen");
        }
    }

    pub(crate) fn on_index_ready(
        &mut self,
        _: &gpui::Entity<TextInput>,
        _: &IndexReady,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let keyword = self.panel.waiting_for_keyword();
        let Some(keys) = self.panel.resume_index(&self.state, &self.window_id, cx) else {
            return;
        };
        self.track_suggestions();
        if keyword {
            self.request_remote(window, cx);
            self.request_providers(window, cx);
        }
        super::submit_watch::replaying(|| {
            for key in keys {
                self.panel_msg(PanelMsg::Key(key), window, cx);
            }
        });
        cx.notify();
    }
}
