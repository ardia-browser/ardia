use std::sync::Arc;
use std::time::Duration;

use ardia_engine::{BrowserEngine, EngineTabId};
use ardia_state::{BrowserState, TabId};
use ardia_ui::host_data::HostTopics;

use super::{PICTURE_SCALE, PictureFit, capture_params, may_picture, picture_bytes};
use crate::coordinator::AppCoordinator;

const CAPTURE_DEADLINE: Duration = Duration::from_secs(2);

fn only_tab_in_window(state: &BrowserState, tab: &TabId) -> bool {
    state
        .tab(tab.as_str())
        .and_then(|listed| state.window(listed.window_id.as_str()))
        .is_some_and(|window| matches!(window.tab_ids.as_slice(), [only] if only == tab))
}

fn may_defer_refresh(state: &BrowserState, tab: &TabId) -> bool {
    !state.settings.previews_pages_on_tab_hover() && only_tab_in_window(state, tab)
}

async fn capture(engine: Arc<dyn BrowserEngine>, tab: EngineTabId) -> Option<Vec<u8>> {
    let reply = engine
        .devtools_call(
            tab,
            "Page.captureScreenshot",
            Some(capture_params()),
            CAPTURE_DEADLINE,
        )
        .await;
    match reply {
        Ok(answer) => picture_bytes(&answer),
        Err(problem) => {
            log::debug!("the tab's switcher picture wasn't taken: {problem}");
            None
        }
    }
}

impl AppCoordinator {
    pub(crate) fn remember_picture(&self, tab: &TabId) {
        let state = self.store.snapshot();
        if !may_picture(&state, tab) {
            return;
        }
        if crate::webkit::page::has(tab) {
            let ask = self.bridge.lock().tab_pictures.ask(tab);
            let me = self.weak();
            let taken = tab.clone();
            crate::webkit::page::picture(
                tab,
                PICTURE_SCALE,
                Box::new(move |bytes| {
                    let Some(bytes) = bytes else {
                        return;
                    };
                    if let Some(me) = me.upgrade() {
                        me.switcher_picture_bytes_taken(taken, ask, bytes, PictureFit::Cap);
                    }
                }),
            );
            return;
        }
        let Some((engine, engine_tab)) = self.engine().zip(self.engine_tab(tab)) else {
            return;
        };
        let ask = self.bridge.lock().tab_pictures.ask(tab);
        let me = self.weak();
        let tab = tab.clone();
        self.spawn(async move {
            let Some(bytes) = capture(engine, engine_tab).await else {
                return;
            };
            if let Some(me) = me.upgrade() {
                me.switcher_picture_bytes_taken(tab, ask, bytes, PictureFit::Shrink);
            }
        });
    }

    pub(crate) fn settle_picture(&self, tab: &TabId) {
        if !crate::webkit::page::has(tab)
            && may_defer_refresh(&self.store.snapshot(), tab)
            && self.bridge.lock().tab_pictures.defer_refresh(tab)
        {
            return;
        }
        self.remember_picture(tab);
    }

    pub(super) fn refresh_deferred_picture(&self, tab: &TabId) {
        let awake = self
            .store
            .snapshot()
            .tab(tab.as_str())
            .is_some_and(|listed| listed.page.has_page());
        if awake {
            self.remember_picture(tab);
        }
    }

    fn switcher_picture_bytes_taken(&self, tab: TabId, ask: u64, bytes: Vec<u8>, fit: PictureFit) {
        let state = self.store.snapshot();
        {
            let mut bridge = self.bridge.lock();
            bridge.tab_pictures.forget_closed(&state);
            if !may_picture(&state, &tab) || !bridge.tab_pictures.is_latest_ask(&tab, ask) {
                return;
            }
            bridge.tab_pictures.keep_fitted_bytes(tab, bytes, fit);
        }
        self.signal.emit(HostTopics::PICTURES);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ardia_state::settings::SettingsPatch;
    use ardia_state::windows::WindowKind;
    use ardia_state::{Action, BrowserStore, ids::IdGen};

    #[test]
    fn a_lone_tab_defers_its_refresh_only_without_hover_previews() {
        let store = BrowserStore::in_memory(
            BrowserState::from_session(
                ardia_state::persistence::session::SessionData::fresh(Default::default()),
                1,
            ),
            IdGen::with_launch("tab-pictures"),
        );
        let window = store
            .dispatch(Action::OpenWindow {
                kind: WindowKind::Main,
                profile: None,
                url: Some("https://notes.test/".into()),
                frame: None,
            })
            .unwrap()
            .window
            .unwrap();
        let tab = store
            .snapshot()
            .active_tab(window.as_str())
            .unwrap()
            .id
            .clone();
        assert!(may_defer_refresh(&store.snapshot(), &tab));
        store
            .dispatch(Action::UpdateSettings {
                patch: SettingsPatch::new().set("showPagePreviewInTabHoverMenu", true),
                from_sync: false,
            })
            .unwrap();
        assert!(!may_defer_refresh(&store.snapshot(), &tab));
    }
}
