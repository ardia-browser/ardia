use std::collections::VecDeque;

use state::history::same_entry;
use state::{Action, Millis, ProfileId, TabId};

use super::WebKitNavigation;
use crate::coordinator::AppCoordinator;

const MAX_WAITING_VISITS: usize = 1024;

pub(super) struct WaitingVisit {
    profile: ProfileId,
    folder: String,
    url: String,
    title: String,
    at: Millis,
}

impl WaitingVisit {
    fn deleted_by(&self, action: &Action) -> bool {
        match action {
            Action::RemoveHistory { url, .. } => same_entry(&self.url, url),
            Action::RemoveHistoryPages { urls, .. } | Action::DropHistoryPages { urls, .. } => {
                urls.iter().any(|url| same_entry(&self.url, url))
            }
            Action::ClearHistory { since, until, .. } => {
                since.is_none_or(|since| self.at >= since) && self.at <= *until
            }
            Action::DropHistoryRanges { ranges, .. } => ranges.as_ref().is_none_or(|ranges| {
                ranges
                    .iter()
                    .any(|(since, until)| (since..=until).contains(&&self.at))
            }),
            _ => false,
        }
    }
}

impl AppCoordinator {
    pub(crate) fn cancel_waiting_visits(&self, action: &Action) {
        let (Action::RemoveHistory { profile, .. }
        | Action::RemoveHistoryPages { profile, .. }
        | Action::DropHistoryPages { profile, .. }
        | Action::ClearHistory { profile, .. }
        | Action::DropHistoryRanges { profile, .. }) = action
        else {
            return;
        };
        let folder = self.store().snapshot().engine_profile(profile);
        let waiting = &mut self.bridge.lock().webkit.waiting_visits;
        waiting.retain(|visit| visit.folder != folder || !visit.deleted_by(action));
    }

    pub(crate) fn save_waiting_visits(&self, profile: &ProfileId) {
        let Some(dir) = self.service_profile_dir(profile) else {
            return;
        };
        let folder = self.store().snapshot().engine_profile(profile);
        let loaded = {
            let waiting = &mut self.bridge.lock().webkit.waiting_visits;
            let (loaded, others): (VecDeque<_>, _) = std::mem::take(waiting)
                .into_iter()
                .partition(|visit| visit.profile == *profile);
            *waiting = others;
            loaded
        };
        for visit in loaded.iter().filter(|visit| visit.folder == folder) {
            self.save_webkit_visit(&dir, visit);
        }
    }

    fn save_webkit_visit(&self, dir: &str, visit: &WaitingVisit) {
        let Some(engine) = self.engine() else {
            return;
        };
        let reply = engine::Services::new(engine.as_ref(), dir)
            .history()
            .record_visit(&visit.url, &visit.title, visit.at);
        self.spawn(async move {
            if let Err(problem) = reply.await {
                log::warn!("couldn't save a WebKit visit: {problem}");
            }
        });
    }

    pub(super) fn note_webkit_visit(&self, tab: &TabId, nav: &WebKitNavigation, settled: bool) {
        if nav.url != nav.committed_url {
            return;
        }
        if let Some((profile, at)) = self.record_visit(tab, &nav.title, Some(&nav.url), None) {
            let visit = WaitingVisit {
                folder: self.store().snapshot().engine_profile(&profile),
                url: nav.url.clone(),
                title: nav.title.clone(),
                profile: profile.clone(),
                at,
            };
            if let Some(dir) = self.service_profile_dir(&profile) {
                self.save_webkit_visit(&dir, &visit);
            } else {
                {
                    let waiting = &mut self.bridge.lock().webkit.waiting_visits;
                    if waiting.len() == MAX_WAITING_VISITS {
                        waiting.pop_front();
                    }
                    waiting.push_back(visit);
                }
                let owner = profile.clone();
                self.with_service_profile(&profile, move |app, _| app.save_waiting_visits(&owner));
            }
        }
        if settled {
            self.flush_deferred_visit(tab, None);
        }
    }

    pub(super) fn webkit_document_committed(&self, tab: &TabId) {
        self.clear_recorded_visit(tab);
        if let Some(icon) = self.bridge.lock().tab_icons.get_mut(tab) {
            icon.page = None;
        }
    }

    pub(super) fn move_webkit_icon_with_its_document(&self, tab: &TabId, url: &str) {
        if let Some(icon) = self
            .bridge
            .lock()
            .tab_icons
            .get_mut(tab)
            .filter(|icon| icon.page.is_some())
        {
            icon.page = Some(url.to_owned());
        }
    }

    pub(super) fn webkit_icons(&self, tab: &TabId, icons: Vec<String>) {
        let icon = icons.into_iter().next();
        self.favicon_for_tab(tab.clone(), icon.clone());
        let Some(icon) = icon else {
            return;
        };
        let recorded = self
            .bridge
            .lock()
            .recorded_visit_pages
            .get(tab)
            .map(|recorded| (recorded.url.clone(), recorded.title.clone()));
        if let Some((url, title)) = recorded {
            self.record_visit(tab, &title, Some(&url), Some(&icon));
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use engine::{BrowserEngine, MockBrowserEngine};
    use state::ids::IdGen;
    use state::persistence::session::{LoadOptions, SessionData};
    use state::windows::WindowKind;
    use state::{Action, BrowserState, BrowserStore};

    use super::*;

    fn webkit_visit_app(url: &str) -> (Arc<AppCoordinator>, TabId, String) {
        let session = SessionData::fresh(LoadOptions::default());
        let store = Arc::new(BrowserStore::in_memory(
            BrowserState::from_session(session, 1_795_000_000_000),
            IdGen::with_launch("w8838"),
        ));
        let engine: Arc<dyn BrowserEngine> = Arc::new(MockBrowserEngine::started());
        let app = AppCoordinator::new(store, engine, crate::CoordinatorConfig::default());
        app.dispatch_quietly(Action::OpenWindow {
            kind: WindowKind::Main,
            profile: None,
            url: Some(url.into()),
            frame: None,
        });
        let snap = app.store().snapshot();
        let win = snap.window_order.last().cloned().unwrap();
        let listed = snap.active_tab(win.as_str()).unwrap();
        let engine_profile = snap.engine_profile(&listed.profile_id);
        (app, listed.id.clone(), engine_profile)
    }

    fn committed(url: &str, title: &str) -> WebKitNavigation {
        WebKitNavigation {
            url: url.to_owned(),
            committed_url: url.to_owned(),
            title: title.to_owned(),
            ..WebKitNavigation::default()
        }
    }

    fn visit_of_page(app: &AppCoordinator, engine_profile: &str, url: &str) -> (u32, String) {
        let snap = app.store().snapshot();
        let entry = snap
            .history
            .get(engine_profile)
            .and_then(|history| history.get(url))
            .expect("history entry");
        (entry.visits, entry.title.clone())
    }

    #[test]
    fn a_webkit_page_that_retitles_itself_keeps_one_history_visit() {
        let url = "https://stream.example/room/42";
        let (app, tab, engine_profile) = webkit_visit_app(url);

        app.note_webkit_visit(&tab, &committed(url, "Live"), false);
        assert_eq!(
            visit_of_page(&app, &engine_profile, url),
            (1, "Live".into())
        );
        app.note_webkit_visit(&tab, &committed(url, "(1) Live"), false);
        assert_eq!(
            visit_of_page(&app, &engine_profile, url),
            (1, "(1) Live".into())
        );
        app.note_webkit_visit(&tab, &committed(url, "(2) Live"), false);
        assert_eq!(
            visit_of_page(&app, &engine_profile, url),
            (1, "(1) Live".into()),
            "a title change inside the coalescing window waits for the timer"
        );
        assert!(
            app.bridge
                .lock()
                .recorded_visit_pages
                .get(&tab)
                .is_some_and(|recorded| recorded.deferred.is_some())
        );

        app.note_webkit_visit(&tab, &committed(url, "(2) Live"), true);
        assert_eq!(
            visit_of_page(&app, &engine_profile, url),
            (1, "(2) Live".into())
        );
        assert!(
            app.bridge
                .lock()
                .recorded_visit_pages
                .get(&tab)
                .is_some_and(|recorded| recorded.deferred.is_none())
        );
    }

    #[test]
    fn a_new_webkit_document_or_url_starts_a_new_history_visit() {
        let url = "https://stream.example/room/42";
        let other = "https://stream.example/room/43";
        let (app, tab, engine_profile) = webkit_visit_app(url);

        app.note_webkit_visit(&tab, &committed(url, "Live"), false);
        app.webkit_document_committed(&tab);
        app.note_webkit_visit(&tab, &committed(url, "Live"), false);
        assert_eq!(visit_of_page(&app, &engine_profile, url).0, 2);

        app.note_webkit_visit(&tab, &committed(other, "Next"), false);
        assert_eq!(visit_of_page(&app, &engine_profile, other).0, 1);
        assert_eq!(visit_of_page(&app, &engine_profile, url).0, 2);

        let mut provisional = committed("https://pending.example/", "Pending");
        provisional.committed_url = other.to_owned();
        app.note_webkit_visit(&tab, &provisional, false);
        app.note_webkit_visit(&tab, &committed("https://empty.example/", ""), false);
        let snap = app.store().snapshot();
        let history = snap.history.get(&engine_profile).expect("history");
        assert!(history.get("https://pending.example/").is_none());
        assert!(history.get("https://empty.example/").is_none());
    }

    fn navigate_and_visit(app: &AppCoordinator, tab: &TabId, nav: &WebKitNavigation) {
        let listed = app.store().snapshot().tab(tab.as_str()).unwrap().clone();
        let (update, _) = app.webkit_navigation_update(tab, &listed, nav);
        app.dispatch_quietly(Action::UpdatePage {
            tab: tab.clone(),
            update,
        });
        app.note_webkit_visit(tab, nav, false);
    }

    fn favicon_of_page(app: &AppCoordinator, engine_profile: &str, url: &str) -> Option<String> {
        let snap = app.store().snapshot();
        snap.history
            .get(engine_profile)
            .and_then(|history| history.get(url))
            .expect("history entry")
            .favicon
            .clone()
    }

    #[test]
    fn a_webkit_in_page_navigation_keeps_its_sites_icon_on_the_history_visit() {
        let home = "https://video.example/";
        let watch = "https://video.example/watch?v=1";
        let elsewhere = "https://other.example/";
        let icon = "data:image/png;base64,AAAA";
        let (app, tab, engine_profile) = webkit_visit_app(home);
        app.favicon_for_tab(tab.clone(), Some(icon.into()));

        navigate_and_visit(&app, &tab, &committed(home, "Home"));
        assert_eq!(
            favicon_of_page(&app, &engine_profile, home),
            Some(icon.into())
        );

        navigate_and_visit(&app, &tab, &committed(watch, "Watch"));
        assert_eq!(
            favicon_of_page(&app, &engine_profile, watch),
            Some(icon.into()),
            "a move within the icon's host sends no new icon list, so the visit keeps the tab's icon"
        );

        navigate_and_visit(&app, &tab, &committed(elsewhere, "Elsewhere"));
        assert_eq!(
            favicon_of_page(&app, &engine_profile, elsewhere),
            None,
            "a page on another host never gets the icon of the site it left"
        );
    }

    #[test]
    fn a_new_webkit_documents_own_icons_replace_the_icon_it_inherited_on_its_history_visit() {
        let docs = "https://office.example/docs/1";
        let sheets = "https://office.example/sheets/2";
        let docs_icon = "data:image/png;base64,RE9DUw==";
        let sheets_icon = "data:image/png;base64,U0hFRVRT";
        let (app, tab, engine_profile) = webkit_visit_app(docs);

        app.webkit_icons(&tab, vec![docs_icon.into()]);
        navigate_and_visit(&app, &tab, &committed(docs, "Doc"));
        assert_eq!(
            favicon_of_page(&app, &engine_profile, docs),
            Some(docs_icon.into())
        );

        let mut provisional = committed(sheets, "Doc");
        provisional.committed_url = docs.to_owned();
        navigate_and_visit(&app, &tab, &provisional);
        app.webkit_document_committed(&tab);
        navigate_and_visit(&app, &tab, &committed(sheets, "Sheet"));
        assert_eq!(
            favicon_of_page(&app, &engine_profile, sheets),
            None,
            "a new document never records the icon of the page it replaced"
        );
        app.webkit_icons(&tab, vec![sheets_icon.into()]);
        assert_eq!(
            favicon_of_page(&app, &engine_profile, sheets),
            Some(sheets_icon.into()),
            "the icons the new document reports refine its visit"
        );
        assert_eq!(
            visit_of_page(&app, &engine_profile, sheets),
            (1, "Sheet".into())
        );
        assert_eq!(
            favicon_of_page(&app, &engine_profile, docs),
            Some(docs_icon.into())
        );
    }

    #[test]
    fn webkit_icons_before_any_titled_visit_record_nothing() {
        let url = "https://quiet.example/";
        let (app, tab, engine_profile) = webkit_visit_app(url);
        navigate_and_visit(&app, &tab, &committed(url, ""));
        app.webkit_icons(&tab, vec!["data:image/png;base64,QUFBQQ==".into()]);
        let snap = app.store().snapshot();
        assert!(
            snap.history
                .get(&engine_profile)
                .is_none_or(|history| history.get(url).is_none())
        );
        assert!(!app.bridge.lock().recorded_visit_pages.contains_key(&tab));
    }

    #[test]
    fn a_closed_webkit_tab_saves_its_pending_title_and_forgets_the_visit() {
        let url = "https://stream.example/room/42";
        let (app, tab, engine_profile) = webkit_visit_app(url);

        app.note_webkit_visit(&tab, &committed(url, "Live"), false);
        app.note_webkit_visit(&tab, &committed(url, "(1) Live"), false);
        app.note_webkit_visit(&tab, &committed(url, "(2) Live"), false);
        assert_eq!(
            visit_of_page(&app, &engine_profile, url),
            (1, "(1) Live".into())
        );

        app.forget_webkit_page(&tab);
        assert_eq!(
            visit_of_page(&app, &engine_profile, url),
            (1, "(2) Live".into())
        );
        assert!(!app.bridge.lock().recorded_visit_pages.contains_key(&tab));
    }

    #[test]
    fn webkit_visits_strip_bidi_overrides_and_keep_one_visit() {
        let url = "https://invoice.example/";
        let (app, tab, engine_profile) = webkit_visit_app(url);
        app.note_webkit_visit(&tab, &committed(url, "Invoice \u{202e}1234"), false);
        assert_eq!(
            visit_of_page(&app, &engine_profile, url),
            (1, "Invoice 1234".into())
        );
        app.webkit_icons(&tab, vec!["data:image/png;base64,AAAA".into()]);
        assert_eq!(
            visit_of_page(&app, &engine_profile, url),
            (1, "Invoice 1234".into())
        );
    }
}
