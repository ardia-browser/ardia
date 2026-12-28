use gpui::{Context, Window};

use crate::omnibox::provider_queries::window_profile;
use crate::window::browser_window::BrowserWindowView;

impl BrowserWindowView {
    pub(super) fn request_providers(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let profile = window_profile(&self.state, &self.window_id);
        let host = std::sync::Arc::clone(&self.host);
        crate::omnibox::provider_queries::query_providers(
            &host,
            profile,
            &mut self.panel,
            window,
            cx,
            |this: &mut Self, answer, window, cx| {
                let state = std::sync::Arc::clone(&this.state);
                let chosen =
                    this.panel
                        .take_provider_rows(answer, &state, &this.window_id, Self::now(), cx);
                if let Some(outcome) = chosen {
                    this.run_submitted(true, outcome, window, cx);
                }
                cx.notify();
            },
        );
    }
}
