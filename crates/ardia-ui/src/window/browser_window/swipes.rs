use std::sync::Arc;

use ardia_state::TabId;
use gpui::{Context, Window};

use super::BrowserWindowView;
use crate::window::layout::Rect;
use crate::window::swipe_done::finished_by_engine;

impl BrowserWindowView {
    pub(super) fn swipe_panes(&self, page: Rect) -> Vec<(TabId, Rect)> {
        let Some(active) = self.state.active_tab(self.window_id.as_str()) else {
            return Vec::new();
        };
        match self.state.split_of(active.id.as_str()) {
            Some(split) => split
                .tab_ids()
                .into_iter()
                .map(|tab| {
                    let pane = self.active_pane(page, &tab);
                    (tab, pane)
                })
                .collect(),
            None => vec![(active.id.clone(), page)],
        }
    }

    pub(super) fn abandon_swipe(&mut self, cx: &mut Context<Self>) -> bool {
        let abandoned = self.swipe.abandon(
            self.host.as_ref(),
            &self.window_id,
            crate::sidebar::motion_clock::now(),
        );
        if abandoned {
            cx.notify();
        }
        abandoned
    }

    pub(super) fn page_swipes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let now = crate::sidebar::motion_clock::now();
        for swipe in self.host.take_page_swipes(&self.window_id) {
            let host = Arc::clone(&self.host);
            let out = finished_by_engine(&swipe).unwrap_or_else(|| {
                let items = crate::window::swipe_overlay::items_for(host.as_ref(), &swipe.tab);
                self.swipe
                    .on_swipe(&swipe, self.swipe.pane_height(), items, now)
            });
            let state = Arc::clone(&self.state);
            let effects = crate::plugins::hooks::swipe(out, self.window_id.as_str(), cx);
            if effects.commit.is_some() {
                ardia_telemetry::counts::count("page_swipe_commits");
            }
            for msg in crate::window::swipe_overlay::effects_msgs(
                &state,
                host.as_ref(),
                &self.window_id,
                effects,
            ) {
                self.handle(msg, window, cx);
            }
        }
    }
}
