use std::sync::Arc;

use state::{BrowserState, TabId, Update};

use super::{LANGUAGE_CHECK_GAP, LANGUAGE_WAIT, TranslateOrigin, never_translated};
use crate::coordinator::AppCoordinator;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Asked {
    request: u64,
    revision: u64,
    on_excluded_site: bool,
}

pub(super) fn excluded(state: &BrowserState, tab: &TabId) -> bool {
    state
        .tab(tab.as_str())
        .is_some_and(|t| never_translated(&state.settings, &t.profile_id, &t.url))
}

impl AppCoordinator {
    pub(super) fn ask_to_translate(&self, tab: &TabId) -> u64 {
        let (revision, state) = self.store.current();
        let on_excluded_site = excluded(&state, tab);
        let book = &mut self.bridge.lock().translate;
        book.generations += 1;
        let request = book.generations;
        let asked = Asked {
            request,
            revision,
            on_excluded_site,
        };
        book.waiting.insert(tab.clone(), asked);
        request
    }

    pub(super) fn still_asked(&self, tab: &TabId, request: u64) -> bool {
        let asked = self.bridge.lock().translate.waiting.get(tab).copied();
        asked.is_some_and(|asked| {
            asked.request == request && (asked.on_excluded_site || !self.tab_never_translated(tab))
        })
    }

    pub(super) fn wait_for_languages(
        self: &Arc<Self>,
        tab: &TabId,
        request: u64,
        sources: Vec<String>,
        target: String,
        origin: TranslateOrigin,
    ) {
        self.translate_toast(
            tab,
            &format!("Translating to {}…", self.language_name(&target)),
            Some("Starts once the languages have downloaded"),
            false,
        );
        let (me, clock, tab) = (self.weak(), self.clock(), tab.clone());
        self.spawn(async move {
            let until = clock.now() + LANGUAGE_WAIT;
            while clock.now() < until {
                if clock.sleep("translate", LANGUAGE_CHECK_GAP).await.is_err() {
                    return;
                }
                let mut downloaded = None;
                for source in &sources {
                    let Some(ready) = me
                        .upgrade()
                        .filter(|app| app.still_asked(&tab, request))
                        .map(|app| app.translator().ready(source, &target))
                    else {
                        return;
                    };
                    if ready.await == Ok(true) {
                        downloaded = Some(source.clone());
                        break;
                    }
                }
                if downloaded.is_none() {
                    continue;
                }
                if let Some(app) = me
                    .upgrade()
                    .filter(|app| app.still_asked(&tab, request) && clock.now() < until)
                {
                    if let Some((of, _, waiting)) =
                        app.bridge.lock().translate.asked_downloads.get_mut(&tab)
                        && *of == request
                    {
                        waiting.retain(|source| Some(source) != downloaded.as_ref());
                    }
                    app.translate_page_from(tab, request, downloaded, Some(target), origin);
                }
                return;
            }
        });
    }

    pub(crate) fn end_requests_on_newly_excluded_sites(&self, update: &Update) {
        let book = &mut self.bridge.lock().translate;
        book.waiting.retain(|tab, asked| {
            if update.revision <= asked.revision {
                return true;
            }
            let excluded = excluded(&update.state, tab);
            let newly = excluded && !asked.on_excluded_site;
            asked.on_excluded_site = excluded;
            !newly
        });
    }
}
