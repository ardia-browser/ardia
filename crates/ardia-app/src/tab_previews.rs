use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;

use ardia_engine::{EngineEvent, EngineTabId};
use ardia_state::tabs::Tab;
use ardia_state::{BrowserState, TabId};
use ardia_ui::host_data::HostTopics;
use gpui::RenderImage;

use crate::coordinator::{AppCoordinator, Bridge};

pub const KEEP: usize = crate::tab_pictures::KEEP;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PageStamp {
    url: String,
    profile_generation: u64,
    engine: Option<EngineTabId>,
    changes: u64,
    routes: u64,
}

#[derive(Default)]
pub struct TabPreviews {
    previews: HashMap<TabId, (u64, Arc<RenderImage>, PageStamp)>,
    settled_asks: HashMap<TabId, (u64, PageStamp)>,
    changes: HashMap<TabId, u64>,
    addresses: HashMap<TabId, (u64, u64)>,
    kept: u64,
}

impl TabPreviews {
    pub fn stamp(&self, tab: &Tab, url: String, engine: Option<EngineTabId>) -> PageStamp {
        PageStamp {
            url,
            profile_generation: tab.profile_generation,
            engine,
            changes: self.changes.get(&tab.id).copied().unwrap_or(0),
            routes: 0,
        }
    }

    pub fn route_stamp(&self, tab: &Tab, engine: Option<EngineTabId>) -> PageStamp {
        PageStamp {
            routes: self.addresses.get(&tab.id).map_or(0, |(_, routes)| *routes),
            ..self.stamp(tab, tab.url.clone(), engine)
        }
    }

    pub fn preview(&self, tab: &TabId, page: &PageStamp) -> Option<Arc<RenderImage>> {
        let (_, picture, of) = self.previews.get(tab)?;
        (of == page).then(|| Arc::clone(picture))
    }

    pub fn keep(&mut self, tab: TabId, picture: Arc<RenderImage>, page: PageStamp) {
        self.kept += 1;
        self.previews.insert(tab, (self.kept, picture, page));
        while self.previews.len() > KEEP {
            let oldest = self
                .previews
                .iter()
                .min_by_key(|(_, (kept, _, _))| *kept)
                .map(|(tab, _)| tab.clone());
            match oldest {
                Some(tab) => self.previews.remove(&tab),
                None => break,
            };
        }
    }

    pub fn page_changed(&mut self, tab: &TabId) -> bool {
        *self.changes.entry(tab.clone()).or_default() += 1;
        self.previews.remove(tab).is_some()
    }

    pub fn address_changed(&mut self, tab: &TabId, url: &str) -> bool {
        let mut hasher = DefaultHasher::new();
        url.hash(&mut hasher);
        let address = hasher.finish();
        match self.addresses.get_mut(tab) {
            None => {
                self.addresses.insert(tab.clone(), (address, 0));
                false
            }
            Some((last, _)) if *last == address => false,
            Some((last, routes)) => {
                *last = address;
                *routes += 1;
                self.previews.remove(tab).is_some()
            }
        }
    }

    pub fn keep_tabs(&mut self, open: impl Fn(&TabId) -> bool) {
        self.previews.retain(|tab, _| open(tab));
        self.settled_asks.retain(|tab, _| open(tab));
        self.changes.retain(|tab, _| open(tab));
        self.addresses.retain(|tab, _| open(tab));
    }

    fn clear(&mut self) {
        self.previews.clear();
        self.settled_asks.clear();
    }
}

pub fn ardia_page(url: &str) -> bool {
    url.starts_with("ardia:") || ardia_ui::pages::is_internal(url)
}

pub(crate) fn page_of(bridge: &Bridge, tab: &Tab) -> PageStamp {
    let engine = bridge.tabs.by_left(&tab.id).copied();
    bridge.tab_previews.route_stamp(tab, engine)
}

fn settled_in_front<'a>(state: &'a BrowserState, tab: &TabId) -> Option<&'a Tab> {
    let listed = state.tab(tab.as_str())?;
    let window = state.window(listed.window_id.as_str())?;
    let in_front = state
        .active_tab(listed.window_id.as_str())
        .is_some_and(|active| active.id == *tab);
    let private = listed.profile_id.is_incognito()
        || window.kind == ardia_state::windows::WindowKind::Incognito;
    (in_front && !private && !listed.live.loading && !ardia_page(&listed.url)).then_some(&**listed)
}

pub(crate) fn landed(
    bridge: &mut Bridge,
    state: &BrowserState,
    tab: &TabId,
    ask: u64,
    picture: &Arc<RenderImage>,
) {
    let Some((settled, asked)) = bridge.tab_previews.settled_asks.remove(tab) else {
        return;
    };
    if settled != ask || !state.settings.show_page_preview_in_tab_hover_menu {
        return;
    }
    let still = settled_in_front(state, tab).is_some_and(|listed| page_of(bridge, listed) == asked);
    if still {
        bridge
            .tab_previews
            .keep(tab.clone(), Arc::clone(picture), asked);
    }
}

impl AppCoordinator {
    pub(crate) fn remember_settled_picture(&self, tab: &TabId) {
        let state = self.store.snapshot();
        let chromium = !self.is_webkit_page(tab);
        let settled = {
            let mut bridge = self.bridge.lock();
            bridge.tab_previews.settled_asks.remove(tab);
            if !state.settings.show_page_preview_in_tab_hover_menu {
                bridge.tab_previews.clear();
                None
            } else {
                settled_in_front(&state, tab)
                    .filter(|_| chromium && bridge.tabs.by_left(tab).is_some())
                    .map(|listed| {
                        (
                            bridge.tab_pictures.latest_ask(tab),
                            page_of(&bridge, listed),
                        )
                    })
            }
        };
        self.remember_picture(tab);
        if let Some((before, page)) = settled {
            let mut bridge = self.bridge.lock();
            if let Some(ask) = bridge
                .tab_pictures
                .latest_ask(tab)
                .filter(|ask| Some(*ask) != before)
            {
                bridge
                    .tab_previews
                    .settled_asks
                    .insert(tab.clone(), (ask, page));
            }
        }
    }

    pub(crate) fn preview_of(&self, tab: &TabId) -> Option<Arc<RenderImage>> {
        if self.picture_of(tab).is_none() {
            self.bridge.lock().tab_previews.previews.remove(tab);
            return None;
        }
        let state = self.store.snapshot();
        let listed = state.tab(tab.as_str())?;
        let window = state.window(listed.window_id.as_str())?;
        if listed.live.loading
            || listed.page.is_asleep()
            || ardia_page(&listed.url)
            || crate::reconcile::shown_tabs(&state, window).contains(tab)
        {
            return None;
        }
        let bridge = self.bridge.lock();
        bridge.tab_previews.preview(tab, &page_of(&bridge, listed))
    }

    pub(crate) fn note_page_identity(&self, event: &EngineEvent) {
        let (engine_tab, url) = match event {
            EngineEvent::DocumentCommitted { tab } | EngineEvent::RendererGone { tab, .. } => {
                (*tab, None)
            }
            EngineEvent::UrlChanged { tab, url } => (*tab, Some(url.as_str())),
            _ => return,
        };
        let Some(tab) = self.state_tab(engine_tab) else {
            return;
        };
        let (preview_ended, figure_ended) = {
            let mut bridge = self.bridge.lock();
            match url {
                Some(url) => (bridge.tab_previews.address_changed(&tab, url), false),
                None => (
                    bridge.tab_previews.page_changed(&tab),
                    bridge.tab_memory.take_reading(&tab),
                ),
            }
        };
        if preview_ended {
            self.signal.emit(HostTopics::PICTURES);
        }
        if figure_ended {
            self.signal.emit(HostTopics::MEMORY);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture() -> Arc<RenderImage> {
        Arc::new(RenderImage::new([image::Frame::new(
            image::RgbaImage::new(2, 2),
        )]))
    }

    fn listed(url: &str, profile_generation: u64) -> Tab {
        Tab {
            profile_generation,
            ..Tab::new(
                TabId::new("t"),
                ardia_state::WindowId::new("w"),
                ardia_state::ProfileId::default_profile(),
                url,
                0,
            )
        }
    }

    #[test]
    fn a_preview_is_the_settled_picture_of_the_same_page() {
        let mut previews = TabPreviews::default();
        let engine = EngineTabId::from_raw(7);
        let page = |previews: &TabPreviews, tab: &Tab| previews.route_stamp(tab, engine);
        let tab = listed("https://mail.example/#inbox", 0);
        let settled = page(&previews, &tab);
        let first = picture();
        previews.keep(tab.id.clone(), Arc::clone(&first), settled.clone());
        let kept = previews
            .preview(&tab.id, &page(&previews, &tab))
            .expect("the settled picture");
        assert!(Arc::ptr_eq(&kept, &first));
        let thread = listed("https://mail.example/#inbox/42", 0);
        assert!(
            previews
                .preview(&tab.id, &page(&previews, &thread))
                .is_none(),
            "another route is another page"
        );
        let moved = listed("https://mail.example/#inbox", 1);
        assert!(
            previews
                .preview(&tab.id, &page(&previews, &moved))
                .is_none(),
            "never across a profile move"
        );
        assert!(
            previews
                .preview(&tab.id, &previews.route_stamp(&tab, None))
                .is_none(),
            "never across an engine switch at the same address"
        );
        assert!(
            !previews.address_changed(&tab.id, &tab.url),
            "a tab's first address only records it"
        );
        assert!(previews.preview(&tab.id, &settled).is_some());
        assert!(
            !previews.address_changed(&tab.id, &tab.url),
            "the same address again keeps it"
        );
        assert!(
            previews.address_changed(&tab.id, &thread.url),
            "a route change drops it"
        );
        assert!(
            !previews.address_changed(&tab.id, &tab.url),
            "nothing left to drop"
        );
        assert_ne!(
            page(&previews, &tab),
            settled,
            "so a capture asked before A, B, A can't land as A's preview"
        );
        previews.keep(tab.id.clone(), Arc::clone(&first), page(&previews, &tab));
        assert!(previews.page_changed(&tab.id), "a page change drops it");
        assert!(!previews.page_changed(&tab.id), "and only once");
        assert!(previews.preview(&tab.id, &page(&previews, &tab)).is_none());
        assert!(ardia_page("ardia://extensions/shortcuts"));
        assert!(ardia_page("ardia://history"));
        assert!(!ardia_page("https://ardia.dev/"));
    }

    fn jpeg() -> String {
        use base64::Engine as _;
        let mut bytes = Vec::new();
        image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(
            64,
            40,
            image::Rgba([220, 40, 40, 255]),
        ))
        .to_rgb8()
        .write_to(
            &mut std::io::Cursor::new(&mut bytes),
            image::ImageFormat::Jpeg,
        )
        .expect("jpeg");
        base64::engine::general_purpose::STANDARD.encode(bytes)
    }

    fn world_with_previews() -> crate::tab_lifecycle::tests::World {
        let world = crate::tab_lifecycle::tests::World::new(2);
        world
            .app
            .dispatch_quietly(ardia_state::Action::UpdateSettings {
                patch: ardia_state::settings::SettingsPatch::new()
                    .set("showPagePreviewInTabHoverMenu", true),
                from_sync: false,
            });
        world
    }

    fn settle_a_preview(world: &crate::tab_lifecycle::tests::World, tab: &TabId) {
        use std::time::{Duration, Instant};
        let reply = serde_json::json!({ "data": jpeg() });
        world
            .engine
            .set_devtools_handler("Page.captureScreenshot", move |_, _| Ok(reply.clone()));
        world
            .app
            .dispatch_quietly(ardia_state::Action::ActivateTab { tab: tab.clone() });
        world.pump();
        world.app.remember_settled_picture(tab);
        let deadline = Instant::now() + Duration::from_secs(5);
        while !world
            .app
            .bridge
            .lock()
            .tab_previews
            .previews
            .contains_key(tab)
        {
            assert!(Instant::now() < deadline, "the settled capture lands");
            world.pump();
            world.app.poll_parked();
            std::thread::sleep(Duration::from_millis(5));
        }
        world
            .app
            .dispatch_quietly(ardia_state::Action::ActivateTab {
                tab: world.front.clone(),
            });
        world.pump();
    }

    #[test]
    fn page_changes_reach_previews_through_the_event_pump() {
        let world = world_with_previews();
        let tab = world.hidden[0].clone();
        let engine_tab = world.engine_tab(&tab);
        let url = world
            .app
            .store()
            .snapshot()
            .tab(tab.as_str())
            .expect("the tab")
            .url
            .clone();
        let address = |url: &str| EngineEvent::UrlChanged {
            tab: engine_tab,
            url: url.to_owned(),
        };
        settle_a_preview(&world, &tab);
        assert!(
            world.app.preview_of(&tab).is_some(),
            "a settled capture is the background tab's preview"
        );
        world.engine.emit(address(&url));
        world.pump();
        assert!(
            world.app.preview_of(&tab).is_some(),
            "the same address keeps it"
        );
        world.engine.emit(address("https://elsewhere.example/"));
        world.engine.emit(address(&url));
        world.pump();
        assert!(world.app.preview_of(&tab).is_none(), "A, B, A ends it");
        settle_a_preview(&world, &tab);
        assert!(world.app.preview_of(&tab).is_some());
        world.engine.emit(EngineEvent::RendererGone {
            tab: engine_tab,
            status: "crashed".to_owned(),
            code: 1,
        });
        world.pump();
        assert!(
            world.app.preview_of(&tab).is_none(),
            "a lost renderer ends it"
        );
    }

    #[test]
    fn a_switcher_capture_asked_before_the_settled_one_lands_never_becomes_the_preview() {
        use ardia_ui::UiHost as _;
        use std::time::{Duration, Instant};
        let world = world_with_previews();
        let tab = world.hidden[0].clone();
        let reply = serde_json::json!({ "data": jpeg() });
        world
            .engine
            .set_devtools_handler("Page.captureScreenshot", move |_, _| Ok(reply.clone()));
        world
            .app
            .dispatch_quietly(ardia_state::Action::ActivateTab { tab: tab.clone() });
        world.pump();
        world.app.remember_settled_tab_picture(&tab);
        world.app.remember_tab_picture(&tab);
        let deadline = Instant::now() + Duration::from_secs(5);
        while world.app.picture_of(&tab).is_none() {
            assert!(Instant::now() < deadline, "the switcher's capture lands");
            world.pump();
            world.app.poll_parked();
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(
            !world
                .app
                .bridge
                .lock()
                .tab_previews
                .previews
                .contains_key(&tab)
        );
    }

    #[test]
    fn with_the_preview_row_off_nothing_is_kept() {
        let world = world_with_previews();
        let tab = world.hidden[0].clone();
        settle_a_preview(&world, &tab);
        assert!(world.app.preview_of(&tab).is_some());
        world
            .app
            .dispatch_quietly(ardia_state::Action::UpdateSettings {
                patch: ardia_state::settings::SettingsPatch::new()
                    .set("showPagePreviewInTabHoverMenu", false),
                from_sync: false,
            });
        world
            .app
            .dispatch_quietly(ardia_state::Action::ActivateTab { tab: tab.clone() });
        world.pump();
        world.app.remember_settled_picture(&tab);
        let bridge = world.app.bridge.lock();
        assert!(
            bridge.tab_previews.previews.is_empty(),
            "turning the row off drops what was kept"
        );
        assert!(
            bridge.tab_previews.settled_asks.is_empty(),
            "and nothing new is asked for"
        );
    }

    #[test]
    fn a_capture_that_lands_after_the_row_is_turned_off_is_not_kept() {
        use std::time::{Duration, Instant};
        let world = world_with_previews();
        let tab = world.hidden[0].clone();
        let reply = serde_json::json!({ "data": jpeg() });
        world
            .engine
            .set_devtools_handler("Page.captureScreenshot", move |_, _| Ok(reply.clone()));
        world
            .app
            .dispatch_quietly(ardia_state::Action::ActivateTab { tab: tab.clone() });
        world.pump();
        world.app.remember_settled_picture(&tab);
        assert!(world.app.picture_of(&tab).is_none(), "still in flight");
        assert!(
            world
                .app
                .bridge
                .lock()
                .tab_previews
                .settled_asks
                .contains_key(&tab)
        );
        world
            .app
            .dispatch_quietly(ardia_state::Action::UpdateSettings {
                patch: ardia_state::settings::SettingsPatch::new()
                    .set("showPagePreviewInTabHoverMenu", false),
                from_sync: false,
            });
        let deadline = Instant::now() + Duration::from_secs(5);
        while world.app.picture_of(&tab).is_none() {
            assert!(Instant::now() < deadline, "the capture lands");
            world.pump();
            world.app.poll_parked();
            std::thread::sleep(Duration::from_millis(5));
        }
        let bridge = world.app.bridge.lock();
        assert!(bridge.tab_previews.previews.is_empty());
        assert!(bridge.tab_previews.settled_asks.is_empty());
    }

    #[test]
    fn a_closed_tab_leaves_nothing_behind() {
        let world = world_with_previews();
        let tab = world.hidden[0].clone();
        settle_a_preview(&world, &tab);
        {
            let state = world.app.store.snapshot();
            let listed = state.tab(tab.as_str()).expect("the tab is open");
            let mut bridge = world.app.bridge.lock();
            let page = page_of(&bridge, listed);
            let book = &mut bridge.tab_memory;
            let now = std::time::Instant::now();
            let crate::tab_memory::Want::ReadNow(ticket) = book.want(now) else {
                panic!("a read starts")
            };
            let reading = crate::tab_memory::Found {
                tab: tab.clone(),
                page,
                bytes: Some(7),
                settled: true,
            };
            book.finish(ticket, [reading], now);
            let previews = &bridge.tab_previews;
            assert!(previews.previews.contains_key(&tab));
            assert!(previews.changes.contains_key(&tab));
            assert!(previews.addresses.contains_key(&tab));
            assert!(bridge.tab_memory.has_reading_for(&tab));
        }
        world.app.dispatch_quietly(ardia_state::Action::CloseTabs {
            tabs: vec![tab.clone()],
            last_closes_window: false,
        });
        world.pump();
        let bridge = world.app.bridge.lock();
        let previews = &bridge.tab_previews;
        assert!(!previews.previews.contains_key(&tab));
        assert!(!previews.changes.contains_key(&tab));
        assert!(!previews.addresses.contains_key(&tab));
        assert!(!bridge.tab_memory.has_reading_for(&tab));
    }

    #[test]
    fn the_last_forty_previews_are_kept() {
        let mut previews = TabPreviews::default();
        let tab = listed("https://a.example/", 0);
        let page = previews.stamp(&tab, tab.url.clone(), None);
        for n in 0..45 {
            previews.keep(TabId::new(format!("t{n}")), picture(), page.clone());
        }
        assert_eq!(previews.previews.len(), KEEP);
        assert!(previews.preview(&TabId::new("t0"), &page).is_none());
        assert!(previews.preview(&TabId::new("t44"), &page).is_some());
    }
}
