use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use ardia_engine::Rgba;
use ardia_state::TabId;

use super::LadybirdSink;

#[derive(Clone)]
pub struct PageSpec {
    pub tab: TabId,
    pub profile: String,
    pub data_dir: Option<PathBuf>,
    pub private: bool,
    pub url: String,
    pub dark: bool,
    pub muted: bool,
    pub backdrop: Option<Rgba>,
    pub generation: u64,
    pub sink: LadybirdSink,
}

static NEXT_GENERATION: AtomicU64 = AtomicU64::new(1);

pub fn next_generation() -> u64 {
    NEXT_GENERATION.fetch_add(1, Ordering::Relaxed)
}

#[cfg(target_os = "macos")]
mod mac {
    use std::cell::RefCell;
    use std::collections::HashMap;
    use std::path::PathBuf;
    use std::sync::{Arc, Mutex};

    use ardia_engine::{NativeViewHandle, Rgba};
    use ardia_state::TabId;
    use objc2::MainThreadMarker;
    use objc2::rc::Retained;

    use super::PageSpec;
    use crate::ladybird::hub::{HubSession, ViewNotification};
    use crate::ladybird::view::{ArdiaLadybirdView, can_host_remote_layers, run_on_main_thread};
    use crate::ladybird::{LadybirdEvent, LadybirdNavigation};

    struct LivePage {
        view: Retained<ArdiaLadybirdView>,
        hub: Arc<HubSession>,
        view_id: u64,
        generation: u64,
        muted: bool,
        private: bool,
        profile: String,
        nav: Arc<Mutex<LadybirdNavigation>>,
    }

    thread_local! {
        static PAGES: RefCell<HashMap<TabId, LivePage>> = RefCell::new(HashMap::new());
    }

    static HUBS: Mutex<Option<HashMap<String, Arc<HubSession>>>> = Mutex::new(None);

    fn hub_key(data_dir: Option<&PathBuf>, profile: &str, private: bool) -> String {
        if private {
            "private".to_owned()
        } else {
            let base = data_dir
                .map(|p| p.display().to_string())
                .unwrap_or_default();
            format!("regular:{base}:{profile}")
        }
    }

    fn hub_profile_dir(
        data_dir: Option<&PathBuf>,
        profile: &str,
        private: bool,
    ) -> Option<PathBuf> {
        if private {
            return None;
        }
        let dir = data_dir?;
        let safe = if profile.is_empty() {
            "default"
        } else {
            profile
        };
        Some(dir.join("ladybird").join(safe))
    }

    fn get_or_spawn_hub(
        data_dir: Option<&PathBuf>,
        profile: &str,
        private: bool,
        dark: bool,
    ) -> Option<Arc<HubSession>> {
        let key = hub_key(data_dir, profile, private);
        {
            let guard = HUBS.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(existing) = guard
                .as_ref()
                .and_then(|map| map.get(&key))
                .filter(|hub| hub.is_alive())
            {
                return Some(Arc::clone(existing));
            }
        }
        let profile_dir = hub_profile_dir(data_dir, profile, private);
        let hub = match HubSession::spawn(profile_dir, private, dark) {
            Ok(hub) => hub,
            Err(err) => {
                log::warn!("failed to start ladybird-hub: {err}");
                return None;
            }
        };
        let mut guard = HUBS.lock().unwrap_or_else(|e| e.into_inner());
        guard
            .get_or_insert_with(HashMap::new)
            .insert(key, Arc::clone(&hub));
        Some(hub)
    }

    fn set_remote_context_for_tab(tab: &TabId, generation: u64, context_id: u32) {
        PAGES.with(|pages| {
            if let Some(page) = pages.borrow().get(tab)
                && page.generation == generation
            {
                page.view.set_remote_context_id(context_id);
            }
        });
    }

    pub fn open(spec: PageSpec) -> Option<NativeViewHandle> {
        if let Some(handle) = view(&spec.tab) {
            return Some(handle);
        }
        let mtm = MainThreadMarker::new()?;
        let hub = get_or_spawn_hub(
            spec.data_dir.as_ref(),
            &spec.profile,
            spec.private,
            spec.dark,
        )?;

        let nav_state = Arc::new(Mutex::new(LadybirdNavigation {
            url: spec.url.clone(),
            ..LadybirdNavigation::default()
        }));
        let pending_context_id: Arc<Mutex<Option<u32>>> = Arc::new(Mutex::new(None));

        let listener_tab = spec.tab.clone();
        let listener_generation = spec.generation;
        let listener_sink = Arc::clone(&spec.sink);
        let listener_nav = Arc::clone(&nav_state);
        let listener_pending_ctx = Arc::clone(&pending_context_id);

        let listener = Arc::new(move |note: ViewNotification| match note {
            ViewNotification::RemoteLayer { context_id } => {
                *listener_pending_ctx
                    .lock()
                    .unwrap_or_else(|e| e.into_inner()) = Some(context_id);
                let tab = listener_tab.clone();
                run_on_main_thread(move || {
                    set_remote_context_for_tab(&tab, listener_generation, context_id);
                });
            }
            ViewNotification::PresentedFrame { .. } => {
                listener_sink(listener_tab.clone(), LadybirdEvent::FramePresented);
            }
            ViewNotification::State(state) => {
                let mut nav = listener_nav.lock().unwrap_or_else(|e| e.into_inner());
                let url = if !state.displayed_url.is_empty() {
                    state.displayed_url
                } else {
                    state.url
                };
                if !url.is_empty() {
                    nav.url = url;
                }
                if !state.title.is_empty() {
                    nav.title = state.title;
                }
                nav.loading = state.is_loading;
                nav.can_go_back = state.can_navigate_back;
                nav.can_go_forward = state.can_navigate_forward;
                let snapshot = nav.clone();
                drop(nav);
                listener_sink(listener_tab.clone(), LadybirdEvent::Navigation(snapshot));
                if state.zoom_level.is_finite() && state.zoom_level > 0.0 {
                    listener_sink(listener_tab.clone(), LadybirdEvent::Zoom(state.zoom_level));
                }
                if state.crash_overlay_active {
                    listener_sink(listener_tab.clone(), LadybirdEvent::Crashed);
                }
            }
            ViewNotification::Title(title) => {
                let mut nav = listener_nav.lock().unwrap_or_else(|e| e.into_inner());
                nav.title = title;
                let snapshot = nav.clone();
                drop(nav);
                listener_sink(listener_tab.clone(), LadybirdEvent::Navigation(snapshot));
            }
            ViewNotification::Url(url) => {
                let mut nav = listener_nav.lock().unwrap_or_else(|e| e.into_inner());
                nav.url = url;
                let snapshot = nav.clone();
                drop(nav);
                listener_sink(listener_tab.clone(), LadybirdEvent::Navigation(snapshot));
            }
            ViewNotification::Loading(loading) => {
                let mut nav = listener_nav.lock().unwrap_or_else(|e| e.into_inner());
                nav.loading = loading;
                let snapshot = nav.clone();
                drop(nav);
                listener_sink(listener_tab.clone(), LadybirdEvent::Navigation(snapshot));
            }
            ViewNotification::LoadStart => {
                let mut nav = listener_nav.lock().unwrap_or_else(|e| e.into_inner());
                nav.loading = true;
                let snapshot = nav.clone();
                drop(nav);
                listener_sink(listener_tab.clone(), LadybirdEvent::Navigation(snapshot));
            }
            ViewNotification::LoadFinish(url) => {
                let mut nav = listener_nav.lock().unwrap_or_else(|e| e.into_inner());
                if !url.is_empty() {
                    nav.url = url.clone();
                    nav.committed_url = url.clone();
                }
                nav.loading = false;
                let snapshot = nav.clone();
                drop(nav);
                listener_sink(listener_tab.clone(), LadybirdEvent::Navigation(snapshot));
                listener_sink(listener_tab.clone(), LadybirdEvent::Committed { url });
            }
            ViewNotification::NavigationCommit => {
                let url = listener_nav
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .url
                    .clone();
                if !url.is_empty() {
                    listener_sink(listener_tab.clone(), LadybirdEvent::Committed { url });
                }
            }
            ViewNotification::Find { current, total } => {
                let count = total.map(|n| n as u32);
                let active = if count.unwrap_or(0) == 0 {
                    0
                } else {
                    (current as u32).saturating_add(1)
                };
                listener_sink(
                    listener_tab.clone(),
                    LadybirdEvent::FindMatches(count, active),
                );
            }
            ViewNotification::OpenUrl { url, background } => {
                listener_sink(
                    listener_tab.clone(),
                    LadybirdEvent::OpenUrl { url, background },
                );
            }
            ViewNotification::Close => {
                listener_sink(listener_tab.clone(), LadybirdEvent::WindowClose);
            }
            ViewNotification::Crashed => {
                listener_sink(listener_tab.clone(), LadybirdEvent::Crashed);
            }
            ViewNotification::Snapshot { .. } => {}
        });

        let (view_id, _initial) = match hub.create_view(spec.private, 2.0, spec.dark, listener) {
            Ok(created) => created,
            Err(err) => {
                log::warn!("failed to create Ladybird view for {}: {err}", spec.tab);
                return None;
            }
        };

        let view = ArdiaLadybirdView::new(mtm, Arc::clone(&hub), view_id, spec.backdrop);
        if let Some(ctx) = *pending_context_id.lock().unwrap_or_else(|e| e.into_inner()) {
            view.set_remote_context_id(ctx);
        }

        if can_host_remote_layers() {
            hub.set_hosts_remote_layer(view_id, true);
        }
        hub.set_wants_frame_notifications(view_id, true);
        hub.set_dark_canvas(view_id, spec.dark);
        hub.set_visibility(view_id, true);
        view.push_viewport();

        if spec.muted {
            hub.toggle_mute(view_id);
        }
        if !spec.url.is_empty() {
            hub.load(view_id, &spec.url);
        }

        let handle = view.handle();
        PAGES.with(|pages| {
            pages.borrow_mut().insert(
                spec.tab.clone(),
                LivePage {
                    view,
                    hub,
                    view_id,
                    generation: spec.generation,
                    muted: spec.muted,
                    private: spec.private,
                    profile: spec.profile,
                    nav: nav_state,
                },
            );
        });
        Some(handle)
    }

    pub fn close(tab: &TabId) {
        let removed = PAGES.with(|pages| pages.borrow_mut().remove(tab));
        if let Some(page) = removed {
            page.view.detach_hub();
            page.hub.destroy_view(page.view_id);
        }
    }

    pub fn has(tab: &TabId) -> bool {
        PAGES.with(|pages| pages.borrow().contains_key(tab))
    }

    pub fn view(tab: &TabId) -> Option<NativeViewHandle> {
        PAGES.with(|pages| pages.borrow().get(tab).map(|p| p.view.handle()))
    }

    pub fn generation(tab: &TabId) -> Option<u64> {
        PAGES.with(|pages| pages.borrow().get(tab).map(|p| p.generation))
    }

    pub fn profile_of(tab: &TabId) -> Option<(String, bool)> {
        PAGES.with(|pages| {
            pages
                .borrow()
                .get(tab)
                .map(|p| (p.profile.clone(), p.private))
        })
    }

    pub fn page_url(tab: &TabId) -> Option<String> {
        PAGES.with(|pages| {
            pages
                .borrow()
                .get(tab)
                .map(|p| p.nav.lock().unwrap_or_else(|e| e.into_inner()).url.clone())
        })
    }

    pub fn remote_context_id(tab: &TabId) -> Option<u32> {
        PAGES.with(|pages| {
            pages
                .borrow()
                .get(tab)
                .map(|p| p.view.remote_context_id())
                .filter(|id| *id != 0)
        })
    }

    pub fn load(tab: &TabId, url: &str) {
        PAGES.with(|pages| {
            if let Some(page) = pages.borrow().get(tab) {
                page.hub.load(page.view_id, url);
            }
        });
    }

    pub fn go_back(tab: &TabId) {
        PAGES.with(|pages| {
            if let Some(page) = pages.borrow().get(tab) {
                page.hub.traverse_history(page.view_id, -1);
            }
        });
    }

    pub fn go_forward(tab: &TabId) {
        PAGES.with(|pages| {
            if let Some(page) = pages.borrow().get(tab) {
                page.hub.traverse_history(page.view_id, 1);
            }
        });
    }

    pub fn reload(tab: &TabId, bypass_cache: bool) {
        PAGES.with(|pages| {
            if let Some(page) = pages.borrow().get(tab) {
                page.hub.reload(page.view_id, bypass_cache);
            }
        });
    }

    pub fn stop(tab: &TabId) {
        PAGES.with(|pages| {
            if let Some(page) = pages.borrow().get(tab) {
                page.hub.stop_loading(page.view_id);
            }
        });
    }

    pub fn zoom_step(tab: &TabId, direction: i32) {
        PAGES.with(|pages| {
            if let Some(page) = pages.borrow().get(tab) {
                page.hub.zoom_step(page.view_id, direction);
            }
        });
    }

    pub fn set_muted(tab: &TabId, muted: bool) {
        PAGES.with(|pages| {
            if let Some(page) = pages.borrow_mut().get_mut(tab)
                && page.muted != muted
            {
                page.muted = muted;
                page.hub.toggle_mute(page.view_id);
            }
        });
    }

    pub fn find(tab: &TabId, query: &str, forward: bool, fresh: bool) {
        PAGES.with(|pages| {
            if let Some(page) = pages.borrow().get(tab) {
                if query.is_empty() {
                    page.hub.find_end(page.view_id);
                } else if fresh {
                    page.hub.find(page.view_id, query);
                } else {
                    page.hub.find_next(page.view_id, forward);
                }
            }
        });
    }

    pub fn stop_finding(tab: &TabId) {
        PAGES.with(|pages| {
            if let Some(page) = pages.borrow().get(tab) {
                page.hub.find_end(page.view_id);
            }
        });
    }

    pub fn focus(tab: &TabId) -> bool {
        PAGES.with(|pages| {
            let pages = pages.borrow();
            let Some(page) = pages.get(tab) else {
                return false;
            };
            if let Some(window) = page.view.window() {
                let _ = window.makeFirstResponder(Some(&page.view));
            }
            page.hub.set_focus(page.view_id, true);
            true
        })
    }

    pub fn recolor_backdrop(tab: &TabId, color: Rgba) {
        PAGES.with(|pages| {
            if let Some(page) = pages.borrow().get(tab) {
                page.view.set_backdrop_color(color);
            }
        });
    }

    pub fn end_private_session() {
        let mut guard = HUBS.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(map) = guard.as_mut()
            && let Some(hub) = map.remove("private")
        {
            hub.shutdown();
        }
    }

    pub fn shutdown_all() {
        PAGES.with(|pages| {
            let drained: Vec<LivePage> = {
                let mut map = pages.borrow_mut();
                map.drain().map(|(_, p)| p).collect()
            };
            for page in drained {
                page.view.detach_hub();
                page.hub.destroy_view(page.view_id);
            }
        });
        let mut guard = HUBS.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(map) = guard.as_mut() {
            for (_, hub) in map.drain() {
                hub.shutdown();
            }
        }
    }
}

#[cfg(not(target_os = "macos"))]
mod stub {
    use ardia_engine::{NativeViewHandle, Rgba};
    use ardia_state::TabId;

    use super::PageSpec;

    pub fn open(_spec: PageSpec) -> Option<NativeViewHandle> {
        None
    }
    pub fn close(_tab: &TabId) {}
    pub fn has(_tab: &TabId) -> bool {
        false
    }
    pub fn view(_tab: &TabId) -> Option<NativeViewHandle> {
        None
    }
    pub fn generation(_tab: &TabId) -> Option<u64> {
        None
    }
    pub fn profile_of(_tab: &TabId) -> Option<(String, bool)> {
        None
    }
    pub fn page_url(_tab: &TabId) -> Option<String> {
        None
    }
    pub fn remote_context_id(_tab: &TabId) -> Option<u32> {
        None
    }
    pub fn load(_tab: &TabId, _url: &str) {}
    pub fn go_back(_tab: &TabId) {}
    pub fn go_forward(_tab: &TabId) {}
    pub fn reload(_tab: &TabId, _bypass_cache: bool) {}
    pub fn stop(_tab: &TabId) {}
    pub fn zoom_step(_tab: &TabId, _direction: i32) {}
    pub fn set_muted(_tab: &TabId, _muted: bool) {}
    pub fn find(_tab: &TabId, _query: &str, _forward: bool, _fresh: bool) {}
    pub fn stop_finding(_tab: &TabId) {}
    pub fn focus(_tab: &TabId) -> bool {
        false
    }
    pub fn recolor_backdrop(_tab: &TabId, _color: Rgba) {}
    pub fn end_private_session() {}
    pub fn shutdown_all() {}
}

#[cfg(target_os = "macos")]
pub use mac::*;
#[cfg(not(target_os = "macos"))]
pub use stub::*;
