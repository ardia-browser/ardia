use std::sync::Arc;
use std::time::Duration;

use engine::{BrowserEngine, EngineTabId};
use state::{BrowserState, TabId};
use ui::host_data::HostTopics;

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
        let Some(page) = state.tab(tab.as_str()).map(|listed| listed.url.clone()) else {
            return;
        };
        if crate::webkit::page::has(tab) {
            let ask = self.bridge.lock().tab_pictures.ask(tab, &page);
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
        let ask = self.bridge.lock().tab_pictures.ask(tab, &page);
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
            let page = state
                .tab(tab.as_str())
                .and_then(|listed| bridge.tab_pictures.page_since_ask(&tab, &listed.url));
            bridge.tab_pictures.keep_fitted_bytes(tab, page, bytes, fit);
        }
        self.signal.emit(HostTopics::PICTURES);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use state::settings::SettingsPatch;
    use state::windows::WindowKind;
    use state::{Action, BrowserStore, ids::IdGen};

    fn move_to(app: &AppCoordinator, tab: &TabId, url: &str) {
        app.store
            .dispatch(Action::UpdatePage {
                tab: tab.clone(),
                update: state::actions::PageUpdate {
                    url: Some(url.into()),
                    ..Default::default()
                },
            })
            .unwrap();
    }

    #[test]
    fn a_tab_that_moves_to_another_page_keeps_no_hover_picture_of_the_last_one() {
        let app = crate::host_window::conformance::coordinator("moved-picture");
        let window = app
            .store
            .dispatch(Action::OpenWindow {
                kind: WindowKind::Main,
                profile: None,
                url: Some("https://recipes.test/".into()),
                frame: None,
            })
            .unwrap()
            .window
            .unwrap();
        let tab = app
            .store
            .snapshot()
            .active_tab(window.as_str())
            .unwrap()
            .id
            .clone();
        let take = |asked_on: &str, landed_on: &str| {
            move_to(&app, &tab, asked_on);
            let ask = app.bridge.lock().tab_pictures.ask(&tab, asked_on);
            move_to(&app, &tab, landed_on);
            app.switcher_picture_bytes_taken(tab.clone(), ask, vec![1], PictureFit::Shrink);
            let job = app.bridge.lock().tab_pictures.wanted(&tab).1.unwrap();
            let image = Arc::new(gpui::RenderImage::new([image::Frame::new(
                image::RgbaImage::new(2, 2),
            )]));
            app.bridge
                .lock()
                .tab_pictures
                .decoded(&tab, job.capture, Some(image));
        };

        take("https://recipes.test/", "https://recipes.test/");
        assert!(app.saved_picture_of(&tab).is_some());
        move_to(&app, &tab, "https://reports.test/");
        assert!(app.saved_picture_of(&tab).is_none());
        assert!(app.picture_of(&tab).is_some());

        take("https://recipes.test/", "https://reports.test/");
        assert!(app.saved_picture_of(&tab).is_none());
    }

    #[test]
    fn a_lone_tab_defers_its_refresh_only_without_hover_previews() {
        let store = BrowserStore::in_memory(
            BrowserState::from_session(
                state::persistence::session::SessionData::fresh(Default::default()),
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
