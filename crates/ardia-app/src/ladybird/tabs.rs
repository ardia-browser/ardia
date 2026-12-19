use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use ardia_state::actions::{NewTab, PageUpdate};
use ardia_state::engines::tab_engine;
use ardia_state::model::PageEngine;
use ardia_state::tabs::FindState;
use ardia_state::windows::ToastKind;
use ardia_state::{Action, BrowserState, TabId};
use ardia_ui::host::HostTabView;

use super::page::{self, PageSpec};
use super::{LadybirdEvent, LadybirdSink, runtime};
use crate::coordinator::AppCoordinator;

#[derive(Default)]
pub struct LadybirdBook {
    applied_muted: HashMap<TabId, bool>,
    stores: HashMap<TabId, (String, bool)>,
    finding: HashMap<TabId, String>,
    visited: HashMap<TabId, String>,
    notified_unavailable: bool,
    failed: HashSet<TabId>,
}

fn ladybird_shown_tabs(state: &BrowserState) -> HashSet<TabId> {
    let mut shown: HashSet<TabId> = state
        .windows
        .values()
        .filter(|window| window.kind.has_tabs())
        .flat_map(|window| crate::reconcile::shown_tabs(state, window))
        .collect();
    shown.extend(crate::reader::shown_tabs(state));
    shown
}

impl AppCoordinator {
    pub fn offers_ladybird(&self) -> bool {
        self.offers_webkit() && runtime::available()
    }

    pub(crate) fn check_ladybird(&self, state: &BrowserState) -> bool {
        if self.offers_ladybird() {
            return true;
        }
        if let Some(window) = self.command_window(state) {
            let toast = ardia_ui::popovers::toast::toast(
                runtime::unavailable_reason().to_string(),
                ToastKind::Info,
                None,
                ardia_state::store::now_ms(),
            );
            self.dispatch_quietly(Action::PushToast { window, toast });
        }
        false
    }

    pub fn is_ladybird_page(&self, tab: &TabId) -> bool {
        page::has(tab)
    }

    fn ladybird_sink(&self, generation: u64) -> LadybirdSink {
        let me = self.weak();
        Arc::new(move |tab: TabId, event: LadybirdEvent| {
            if let Some(coordinator) = me.upgrade() {
                coordinator.post(move |c| c.on_ladybird_event(tab, generation, event));
            }
        })
    }

    fn ladybird_spec(&self, state: &BrowserState, tab: &TabId) -> Option<PageSpec> {
        let listed = state.tab(tab.as_str())?;
        let url = listed
            .live
            .navigation
            .clone()
            .unwrap_or_else(|| listed.url.clone());
        let generation = page::next_generation();
        Some(PageSpec {
            tab: tab.clone(),
            profile: state.engine_profile(&listed.profile_id),
            data_dir: self.config.data_dir.clone(),
            private: listed.is_incognito(),
            url,
            dark: self.system_dark(),
            muted: ardia_state::mute::silenced(state, listed),
            backdrop: Some(crate::reconcile::contents_background(
                state,
                &listed.window_id,
                self.system_dark(),
            )),
            generation,
            sink: self.ladybird_sink(generation),
        })
    }

    pub(crate) fn materialize_ladybird(&self, state: &BrowserState, tab: &TabId) -> bool {
        if !self.offers_webkit() {
            return false;
        }
        let engine = tab_engine(state, tab.as_str());
        if engine != PageEngine::Ladybird {
            self.bridge.lock().ladybird.failed.remove(tab);
            if page::has(tab) {
                self.close_ladybird_page(tab);
            }
            return false;
        }
        if !page::has(tab) && !runtime::available() {
            let warn =
                !std::mem::replace(&mut self.bridge.lock().ladybird.notified_unavailable, true);
            if warn {
                self.check_ladybird(state);
            }
            return true;
        }
        if !page::has(tab) {
            if self.bridge.lock().ladybird.failed.contains(tab) {
                return true;
            }
            let Some(spec) = self.ladybird_spec(state, tab) else {
                return true;
            };
            let muted = spec.muted;
            let store = (spec.profile.clone(), spec.private);
            if page::open(spec).is_none() {
                self.bridge.lock().ladybird.failed.insert(tab.clone());
                if let Some(window) = self.command_window(state) {
                    let toast = ardia_ui::popovers::toast::toast(
                        "Ladybird could not start. Check the runtime and switch engines to retry."
                            .to_string(),
                        ToastKind::Info,
                        None,
                        ardia_state::store::now_ms(),
                    );
                    self.dispatch_quietly(Action::PushToast { window, toast });
                }
                return true;
            }
            {
                let mut bridge = self.bridge.lock();
                bridge.ladybird.applied_muted.insert(tab.clone(), muted);
                bridge.ladybird.stores.insert(tab.clone(), store);
            }
            log::debug!("{tab} opens in Ladybird (LibWeb)");
            self.mark_dirty();
        }
        if crate::webkit::page::has(tab) {
            self.close_webkit_page(tab);
        }
        if let (Some(engine_tab), Some(chromium)) = (self.engine_tab(tab), self.engine()) {
            self.retire_engine_tab(tab, engine_tab, &chromium);
        }
        true
    }

    pub(crate) fn close_ladybird_page(&self, tab: &TabId) {
        self.forget_ladybird_page(tab);
        page::close(tab);
        if let Some(listed) = self.store().snapshot().tab(tab.as_str()) {
            self.touch(listed.window_id.clone());
        }
    }

    pub(crate) fn forget_ladybird_page(&self, tab: &TabId) {
        let mut bridge = self.bridge.lock();
        bridge.ladybird.applied_muted.remove(tab);
        bridge.ladybird.stores.remove(tab);
        bridge.ladybird.finding.remove(tab);
        bridge.ladybird.visited.remove(tab);
        drop(bridge);
        self.mark_dirty();
    }

    pub(crate) fn reconcile_ladybird(&self, state: &BrowserState) {
        if !self.offers_webkit() {
            return;
        }
        let live: Vec<TabId> = {
            let mut bridge = self.bridge.lock();
            bridge.ladybird.failed.retain(|tab| {
                state.tabs.contains_key(tab)
                    && tab_engine(state, tab.as_str()) == PageEngine::Ladybird
            });
            bridge.ladybird.stores.keys().cloned().collect()
        };
        let has_incognito = state
            .windows
            .values()
            .any(|window| window.profile_id.is_incognito());
        if !has_incognito {
            page::end_private_session();
        }
        if live.is_empty() {
            return;
        }
        let shown = ladybird_shown_tabs(state);
        for tab in live {
            let Some(listed) = state.tab(tab.as_str()) else {
                self.close_ladybird_page(&tab);
                continue;
            };
            if tab_engine(state, tab.as_str()) != PageEngine::Ladybird {
                self.close_ladybird_page(&tab);
                continue;
            }
            let wanted_store = (
                state.engine_profile(&listed.profile_id),
                listed.is_incognito(),
            );
            let store_changed = self
                .bridge
                .lock()
                .ladybird
                .stores
                .get(&tab)
                .is_some_and(|bound| *bound != wanted_store);
            if store_changed {
                self.close_ladybird_page(&tab);
                continue;
            }
            if !shown.contains(&tab)
                && matches!(
                    listed.page.kind,
                    ardia_state::model::PageKind::Frozen { .. }
                        | ardia_state::model::PageKind::Asleep
                )
            {
                self.close_ladybird_page(&tab);
                continue;
            }
            let silenced = ardia_state::mute::silenced(state, listed);
            let applied = self.bridge.lock().ladybird.applied_muted.get(&tab).copied();
            if applied != Some(silenced) {
                page::set_muted(&tab, silenced);
                self.bridge
                    .lock()
                    .ladybird
                    .applied_muted
                    .insert(tab.clone(), silenced);
            }
            let color =
                crate::reconcile::contents_background(state, &listed.window_id, self.system_dark());
            page::recolor_backdrop(&tab, color);
        }
    }

    pub(crate) fn ladybird_views(&self, tab: &TabId) -> Option<HostTabView> {
        let handle = page::view(tab)?;
        Some(HostTabView {
            tab_id: tab.clone(),
            page_view: Some(handle),
            devtools_view: None,
        })
    }

    pub(crate) fn ladybird_go_back(&self, tab: &TabId) -> bool {
        page::has(tab).then(|| page::go_back(tab)).is_some()
    }

    pub(crate) fn ladybird_go_forward(&self, tab: &TabId) -> bool {
        page::has(tab).then(|| page::go_forward(tab)).is_some()
    }

    pub(crate) fn ladybird_reload(&self, tab: &TabId, ignore_cache: bool) -> bool {
        page::has(tab)
            .then(|| page::reload(tab, ignore_cache))
            .is_some()
    }

    pub(crate) fn ladybird_stop(&self, tab: &TabId) -> bool {
        page::has(tab).then(|| page::stop(tab)).is_some()
    }

    pub(crate) fn ladybird_zoom_step(&self, tab: &TabId, direction: i32) -> bool {
        page::has(tab)
            .then(|| page::zoom_step(tab, direction))
            .is_some()
    }

    pub(crate) fn ladybird_find(&self, tab: &TabId, query: &str, forward: bool) -> bool {
        if !page::has(tab) {
            return false;
        }
        if query.is_empty() {
            page::stop_finding(tab);
            self.bridge.lock().ladybird.finding.remove(tab);
            return true;
        }
        let fresh = self
            .bridge
            .lock()
            .ladybird
            .finding
            .get(tab)
            .map(String::as_str)
            != Some(query);
        self.bridge
            .lock()
            .ladybird
            .finding
            .insert(tab.clone(), query.to_owned());
        page::find(tab, query, forward, fresh);
        true
    }

    pub(crate) fn ladybird_stop_finding(&self, tab: &TabId) -> bool {
        if !page::has(tab) {
            return false;
        }
        page::stop_finding(tab);
        self.bridge.lock().ladybird.finding.remove(tab);
        true
    }

    pub(crate) fn on_ladybird_event(&self, tab: TabId, generation: u64, event: LadybirdEvent) {
        let state = self.store().snapshot();
        let Some(listed) = state.tab(tab.as_str()).cloned() else {
            return;
        };
        if page::generation(&tab) != Some(generation) {
            return;
        }
        match event {
            LadybirdEvent::Navigation(nav) => {
                let previous = listed.url.clone();
                let mut update = PageUpdate {
                    title: (!nav.title.is_empty()).then(|| nav.title.clone()),
                    loading: Some(nav.loading),
                    can_go_back: Some(nav.can_go_back),
                    can_go_forward: Some(nav.can_go_forward),
                    ..PageUpdate::default()
                };
                let blank = nav.url == "about:blank" && listed.url.is_empty();
                let moved = !nav.url.is_empty() && nav.url != listed.url && !blank;
                if moved {
                    update.url = Some(nav.url.clone());
                }
                if !nav.loading {
                    update.progress = Some(0.0);
                }
                self.adjust_page_update(&tab, &mut update);
                self.dispatch_quietly(Action::UpdatePage {
                    tab: tab.clone(),
                    update,
                });
                self.note_ladybird_visit(&tab, &listed, &nav);
                if moved {
                    self.follow_site_choice(&tab, PageEngine::Ladybird, &nav.url, &previous);
                }
            }
            LadybirdEvent::Committed { url } => {
                self.note_document(&tab, PageEngine::Ladybird);
                if !url.is_empty() && url != "about:blank" {
                    self.finish_swap_if_waiting(&tab);
                }
            }
            LadybirdEvent::FramePresented => {
                self.finish_swap_if_waiting(&tab);
            }
            LadybirdEvent::Zoom(zoom) => {
                if zoom.is_finite()
                    && (0.25..=5.0).contains(&zoom)
                    && (listed.zoom - zoom).abs() > 1e-6
                {
                    self.dispatch_quietly(Action::SetZoom { tab, zoom });
                }
            }
            LadybirdEvent::FindMatches(count, active) => {
                let current = listed.live.find.clone();
                if current.open {
                    self.dispatch_quietly(Action::SetFind {
                        tab,
                        find: FindState {
                            count,
                            active,
                            ..current
                        },
                    });
                }
            }
            LadybirdEvent::OpenUrl { url, background } => {
                if ardia_state::engines::site_of(&url).is_none() {
                    return;
                }
                self.dispatch_quietly(Action::NewTab {
                    window: listed.window_id.clone(),
                    tab: NewTab {
                        url: Some(url),
                        profile: Some(listed.profile_id.clone()),
                        opener: Some(tab),
                        background,
                        ..NewTab::default()
                    },
                });
                self.mark_dirty();
            }
            LadybirdEvent::WindowClose => {
                let _ = self.dispatch_action(Action::CloseTabs {
                    tabs: vec![tab],
                    last_closes_window: false,
                });
            }
            LadybirdEvent::Crashed => {
                self.dispatch_quietly(Action::UpdatePage {
                    tab,
                    update: PageUpdate {
                        loading: Some(false),
                        fullscreen: Some(false),
                        ..PageUpdate::default()
                    },
                });
            }
        }
    }

    fn note_ladybird_visit(
        &self,
        tab: &TabId,
        listed: &ardia_state::tabs::Tab,
        nav: &super::LadybirdNavigation,
    ) {
        let web = nav.url.starts_with("https://") || nav.url.starts_with("http://");
        if !web || nav.title.is_empty() || listed.is_incognito() {
            return;
        }
        let key = format!("{}\n{}", nav.url, nav.title);
        let fresh = self.bridge.lock().ladybird.visited.get(tab) != Some(&key);
        if !fresh {
            return;
        }
        self.bridge.lock().ladybird.visited.insert(tab.clone(), key);
        self.dispatch_quietly(Action::RecordVisit {
            profile: listed.profile_id.clone(),
            url: nav.url.clone(),
            title: nav.title.clone(),
            favicon: listed.favicon.clone(),
        });
    }
}
