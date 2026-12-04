use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use ardia_engine::EngineResult;
use ardia_state::{BrowserState, TabId};
use ardia_ui::host_data::HostTopics;
use base64::Engine as _;
use gpui::RenderImage;
use serde_json::{Value, json};

use crate::coordinator::AppCoordinator;
use crate::page_overlays::PageOverlayBook;

pub const KEEP: usize = 40;
pub const PICTURE_SCALE: f64 = 0.25;
pub const PICTURE_QUALITY: u8 = 70;
pub const PICTURE_MAX_WIDTH: u32 = 480;
const CAPTURE_DEADLINE: Duration = Duration::from_secs(2);

#[derive(Default)]
pub struct TabPictures {
    pictures: HashMap<TabId, (u64, Arc<RenderImage>)>,
    taken: u64,
    asked: HashMap<TabId, u64>,
    asks: u64,
}

impl TabPictures {
    pub fn ask(&mut self, tab: &TabId) -> u64 {
        self.asks += 1;
        self.asked.insert(tab.clone(), self.asks);
        self.asks
    }

    pub fn is_latest_ask(&self, tab: &TabId, ask: u64) -> bool {
        self.asked.get(tab) == Some(&ask)
    }

    fn get(&self, tab: &TabId) -> Option<Arc<RenderImage>> {
        self.pictures
            .get(tab)
            .map(|(_, picture)| Arc::clone(picture))
    }

    fn keep(&mut self, tab: TabId, picture: Arc<RenderImage>) {
        self.taken += 1;
        self.pictures.insert(tab, (self.taken, picture));
        while self.pictures.len() > KEEP {
            let oldest = self
                .pictures
                .iter()
                .min_by_key(|(_, (taken, _))| *taken)
                .map(|(tab, _)| tab.clone());
            match oldest {
                Some(tab) => self.pictures.remove(&tab),
                None => break,
            };
        }
    }

    pub fn forget_closed(&mut self, state: &BrowserState) -> bool {
        let before = self.pictures.len();
        self.pictures
            .retain(|tab, _| state.tab(tab.as_str()).is_some());
        self.asked
            .retain(|tab, _| state.tab(tab.as_str()).is_some());
        self.pictures.len() != before
    }

    pub fn len(&self) -> usize {
        self.pictures.len()
    }

    pub fn is_empty(&self) -> bool {
        self.pictures.is_empty()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Picturing {
    Allowed,
    Withheld,
    Never,
}

pub fn picturing(
    state: &BrowserState,
    pages: &PageOverlayBook,
    pages_hidden: bool,
    id: &TabId,
) -> Picturing {
    let Some(tab) = state.tab(id.as_str()) else {
        return Picturing::Never;
    };
    let private = tab.profile_id.is_incognito()
        || state
            .window(tab.window_id.as_str())
            .is_none_or(|window| window.kind == ardia_state::windows::WindowKind::Incognito);
    if private || tab.url.is_empty() {
        Picturing::Never
    } else if pages_hidden || pages.crashed(id) {
        Picturing::Withheld
    } else {
        Picturing::Allowed
    }
}

pub fn pages_hidden() -> bool {
    crate::report::hub().is_some_and(|hub| hub.hides_pages())
}

pub fn capture_params() -> Value {
    json!({
        "format": "jpeg",
        "quality": PICTURE_QUALITY,
        "optimizeForSpeed": true,
    })
}

pub fn shrunk(image: image::RgbaImage) -> image::RgbaImage {
    let (width, height) = (image.width(), image.height());
    let scale = PICTURE_SCALE.min(f64::from(PICTURE_MAX_WIDTH) / f64::from(width.max(1)));
    let to = |side: u32| ((f64::from(side) * scale).round() as u32).max(1);
    if to(width) >= width {
        return image;
    }
    image::imageops::resize(
        &image,
        to(width),
        to(height),
        image::imageops::FilterType::Triangle,
    )
}

pub fn picture_bytes(reply: &Value) -> Option<Vec<u8>> {
    let data = reply.get("data")?.as_str()?;
    base64::engine::general_purpose::STANDARD
        .decode(data)
        .ok()
        .filter(|bytes| !bytes.is_empty())
}

pub fn picture_from_bytes(bytes: &[u8]) -> Option<Arc<RenderImage>> {
    let image = image::load_from_memory(bytes).ok()?.to_rgba8();
    if image.width() == 0 || image.height() == 0 {
        return None;
    }
    let image = shrunk(image);
    Some(Arc::new(RenderImage::new([image::Frame::new(
        ardia_ui::content::drag_card::bgra_from_rgba(image),
    )])))
}

pub fn picture_from_reply(reply: &Value) -> Option<Arc<RenderImage>> {
    picture_from_bytes(&picture_bytes(reply)?)
}

fn captured(reply: EngineResult<Value>) -> Option<Vec<u8>> {
    match reply {
        Ok(answer) => picture_bytes(&answer),
        Err(problem) => {
            log::debug!("the tab's switcher picture wasn't taken: {problem}");
            None
        }
    }
}

impl AppCoordinator {
    fn picturing_now(&self, tab: &TabId) -> Picturing {
        let hidden = pages_hidden();
        let state = self.store.snapshot();
        picturing(&state, &self.bridge.lock().page_overlays, hidden, tab)
    }

    pub(crate) fn remember_picture(&self, tab: &TabId) {
        match self.picturing_now(tab) {
            Picturing::Allowed => {}
            Picturing::Withheld => {
                ardia_telemetry::counts::count("tab_pictures_withheld");
                return;
            }
            Picturing::Never => return,
        }
        let Some((engine, engine_tab)) = self.engine().zip(self.engine_tab(tab)) else {
            return;
        };
        let ask = self.bridge.lock().tab_pictures.ask(tab);
        let reply = engine.devtools_call(
            engine_tab,
            "Page.captureScreenshot",
            Some(capture_params()),
            CAPTURE_DEADLINE,
        );
        let me = self.weak();
        let tab = tab.clone();
        self.spawn(async move {
            let Some(bytes) = captured(reply.await) else {
                return;
            };
            let decoded = crate::counted::thread_under(
                "ardia-tab-picture",
                crate::counted::token(),
                move || {
                    let Some(picture) = picture_from_bytes(&bytes) else {
                        return;
                    };
                    if let Some(me) = me.upgrade() {
                        me.post(move |me| me.switcher_picture_taken(tab, ask, picture));
                    }
                },
            );
            if let Err(problem) = decoded {
                log::debug!("the tab picture's decoder didn't start: {problem}");
            }
        });
    }

    fn switcher_picture_taken(&self, tab: TabId, ask: u64, picture: Arc<RenderImage>) {
        let hidden = pages_hidden();
        let state = self.store.snapshot();
        {
            let mut bridge = self.bridge.lock();
            bridge.tab_pictures.forget_closed(&state);
            if picturing(&state, &bridge.page_overlays, hidden, &tab) != Picturing::Allowed
                || !bridge.tab_pictures.is_latest_ask(&tab, ask)
            {
                return;
            }
            bridge.tab_pictures.keep(tab, picture);
        }
        self.signal.emit(HostTopics::PICTURES);
    }

    pub(crate) fn picture_of(&self, tab: &TabId) -> Option<Arc<RenderImage>> {
        let hidden = pages_hidden();
        let state = self.store.snapshot();
        let bridge = self.bridge.lock();
        if picturing(&state, &bridge.page_overlays, hidden, tab) != Picturing::Allowed {
            return None;
        }
        bridge.tab_pictures.get(tab)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ardia_engine::{BrowserEngine, EngineEvent, MockBrowserEngine, mock::MockCall};
    use ardia_state::persistence::session::{LoadOptions, SessionData};
    use ardia_state::windows::WindowKind;
    use ardia_state::{Action, NewTab, WindowId};
    use ardia_ui::UiHost;

    fn picture() -> Arc<RenderImage> {
        Arc::new(RenderImage::new([image::Frame::new(
            image::RgbaImage::new(2, 2),
        )]))
    }

    fn page_jpeg(width: u32) -> String {
        let mut bytes = Vec::new();
        image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(
            width,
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

    fn settle(app: &AppCoordinator) {
        for _ in 0..12 {
            app.poll_parked();
            if app.pump().rounds == 0 && app.poll_parked() == 0 {
                break;
            }
        }
    }

    struct Pictured {
        app: Arc<AppCoordinator>,
        engine: Arc<MockBrowserEngine>,
        window: WindowId,
    }

    impl Pictured {
        fn new() -> Self {
            let store = Arc::new(ardia_state::BrowserStore::in_memory(
                BrowserState::from_session(
                    SessionData::fresh(LoadOptions::default()),
                    1_795_000_000_000,
                ),
                ardia_state::ids::IdGen::with_launch("pictures"),
            ));
            let engine = Arc::new(MockBrowserEngine::started());
            let reply = json!({ "data": page_jpeg(64) });
            engine.set_devtools_handler("Page.captureScreenshot", move |_, _| Ok(reply.clone()));
            let shared: Arc<dyn BrowserEngine> = engine.clone();
            let app = AppCoordinator::new(store, shared, crate::CoordinatorConfig::default());
            app.set_waker(|| {});
            app.start();
            settle(&app);
            assert!(
                !pages_hidden(),
                "no recording runs in the lib tests, so the process-wide report hub hides nothing"
            );
            let window = app.focused_window().expect("a window");
            Pictured {
                app,
                engine,
                window,
            }
        }

        fn settle(&self) {
            settle(&self.app);
        }

        fn open(&self, url: Option<&str>) -> TabId {
            let tab = self
                .app
                .dispatch_action(Action::NewTab {
                    window: self.window.clone(),
                    tab: NewTab {
                        url: url.map(str::to_owned),
                        ..NewTab::default()
                    },
                })
                .expect("a new tab")
                .tab
                .expect("a tab id");
            self.settle();
            tab
        }

        fn captures(&self) -> usize {
            self.engine
                .calls()
                .into_iter()
                .filter(|call| {
                    matches!(call, MockCall::DevTools(_, method, _) if method == "Page.captureScreenshot")
                })
                .count()
        }

        fn shown_width(&self, tab: &TabId) -> Option<i32> {
            UiHost::tab_picture(self.app.as_ref(), tab).map(|picture| picture.size(0).width.0)
        }

        fn asks_capture(&self, tab: &TabId) -> bool {
            let before = self.captures();
            UiHost::remember_tab_picture(self.app.as_ref(), tab);
            self.captures() != before
        }

        fn picture_taken(&self, tab: &TabId) -> Option<i32> {
            if !self.asks_capture(tab) {
                return None;
            }
            let deadline = std::time::Instant::now() + Duration::from_secs(5);
            loop {
                self.settle();
                if let Some(width) = self.shown_width(tab) {
                    return Some(width);
                }
                if std::time::Instant::now() >= deadline {
                    return None;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
        }

        fn crash(&self, tab: &TabId) {
            let live = self.app.engine_tab(tab).expect("a page");
            self.engine
                .simulate_renderer_crash(live)
                .expect("the page crashes");
            self.settle();
        }

        fn load_again(&self, tab: &TabId) {
            let live = self.app.engine_tab(tab).expect("a page");
            self.engine.emit(EngineEvent::LoadingChanged {
                tab: live,
                loading: true,
            });
            self.settle();
        }
    }

    #[test]
    fn private_and_blank_tabs_are_never_pictured_and_crashed_or_hidden_pages_are_withheld() {
        let p = Pictured::new();
        let page = p.open(Some("https://pictured.example/"));
        let blank = p.open(None);
        let private_window = p
            .app
            .dispatch_action(Action::OpenWindow {
                kind: WindowKind::Incognito,
                profile: None,
                url: Some("https://private.example/".into()),
                frame: None,
            })
            .expect("a private window")
            .window
            .expect("a private window id");
        p.settle();
        let state = p.app.store().snapshot();
        let private = state
            .window(private_window.as_str())
            .expect("the private window")
            .tab_ids[0]
            .clone();
        let mut homeless = (*state).clone();
        let mut moved = (**homeless.tab(page.as_str()).expect("the page")).clone();
        moved.window_id = WindowId::new("gone");
        Arc::make_mut(&mut homeless.tabs).insert(page.clone(), Arc::new(moved));
        let calm = PageOverlayBook::default();
        let gone = EngineEvent::RendererGone {
            tab: p.app.engine_tab(&page).expect("a page"),
            status: "crashed".into(),
            code: 11,
        };
        let closed = TabId::new("closed");
        let mut crashed = PageOverlayBook::default();
        for tab in [&page, &blank, &private, &closed] {
            crashed.apply(tab, &gone, false, None);
        }

        assert_eq!(picturing(&state, &calm, false, &page), Picturing::Allowed);
        assert_eq!(picturing(&state, &calm, true, &page), Picturing::Withheld);
        assert_eq!(
            picturing(&state, &crashed, false, &page),
            Picturing::Withheld
        );
        for hidden in [false, true] {
            for tab in [&blank, &private, &closed] {
                assert_eq!(
                    picturing(&state, &crashed, hidden, tab),
                    Picturing::Never,
                    "{tab} is never pictured, so it isn't counted as withheld"
                );
            }
            assert_eq!(
                picturing(&homeless, &calm, hidden, &page),
                Picturing::Never,
                "a tab whose window is gone is never pictured"
            );
        }
    }

    #[test]
    fn a_crashed_tab_is_neither_pictured_nor_shown_until_it_loads_again() {
        let p = Pictured::new();
        let tab = p.open(Some("https://pictured.example/"));
        assert_eq!(p.picture_taken(&tab), Some(16), "a loaded page is pictured");

        p.crash(&tab);
        assert_eq!(
            p.shown_width(&tab),
            None,
            "a crashed tab shows the sad tab, so no reader gets its old picture"
        );
        assert!(!p.asks_capture(&tab), "a crashed tab isn't captured");

        p.load_again(&tab);
        assert_eq!(p.shown_width(&tab), Some(16));
        assert_eq!(
            p.picture_taken(&tab),
            Some(16),
            "a tab that loads again is captured again"
        );
    }

    #[test]
    fn a_capture_that_lands_after_its_tab_crashed_is_not_kept() {
        let p = Pictured::new();
        let tab = p.open(Some("https://pictured.example/"));
        assert_eq!(p.picture_taken(&tab), Some(16));
        let late = p.app.bridge.lock().tab_pictures.ask(&tab);

        p.crash(&tab);
        p.app.switcher_picture_taken(tab.clone(), late, picture());
        p.load_again(&tab);
        assert_eq!(
            p.shown_width(&tab),
            Some(16),
            "the capture that landed while the tab was crashed was dropped"
        );
    }

    #[test]
    fn the_last_forty_pictures_are_kept() {
        let mut pictures = TabPictures::default();
        for n in 0..45 {
            pictures.keep(TabId::new(format!("t{n}")), picture());
        }
        assert_eq!(pictures.len(), KEEP);
        assert!(pictures.get(&TabId::new("t0")).is_none());
        assert!(pictures.get(&TabId::new("t44")).is_some());
        pictures.keep(TabId::new("t5"), picture());
        pictures.keep(TabId::new("t45"), picture());
        assert!(
            pictures.get(&TabId::new("t5")).is_some(),
            "a retaken picture is fresh again"
        );
        assert!(pictures.get(&TabId::new("t6")).is_none());
    }

    #[test]
    fn only_the_latest_request_for_a_tab_may_land() {
        let mut pictures = TabPictures::default();
        let tab = TabId::new("t");
        let settle = pictures.ask(&tab);
        let opening = pictures.ask(&tab);
        assert!(
            !pictures.is_latest_ask(&tab, settle),
            "an older reply is dropped"
        );
        assert!(pictures.is_latest_ask(&tab, opening));
        assert!(!pictures.is_latest_ask(&TabId::new("other"), opening));
    }

    #[test]
    fn the_capture_never_asks_chromium_to_resize_the_live_page() {
        let params = capture_params();
        assert!(
            params.get("clip").is_none(),
            "a clip with a scale shrinks the live page while it is taken"
        );
        assert!(params.get("captureBeyondViewport").is_none());
        assert_eq!(params["optimizeForSpeed"], true);
        assert_eq!(params["format"], "jpeg");
    }

    #[test]
    fn a_picture_is_shrunk_to_a_quarter_and_never_wider_than_the_limit() {
        let page = shrunk(image::RgbaImage::new(1600, 1000));
        assert_eq!((page.width(), page.height()), (400, 250));
        let retina = shrunk(image::RgbaImage::new(2720, 1700));
        assert_eq!((retina.width(), retina.height()), (PICTURE_MAX_WIDTH, 300));
        let tiny = shrunk(image::RgbaImage::new(3, 2));
        assert_eq!((tiny.width(), tiny.height()), (1, 1));
    }

    #[test]
    fn a_jpeg_reply_becomes_a_picture() {
        let mut bytes = Vec::new();
        image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(
            4,
            3,
            image::Rgba([10, 20, 30, 255]),
        ))
        .to_rgb8()
        .write_to(
            &mut std::io::Cursor::new(&mut bytes),
            image::ImageFormat::Jpeg,
        )
        .expect("jpeg");
        let reply = json!({"data": base64::engine::general_purpose::STANDARD.encode(&bytes)});
        let shown = picture_from_reply(&reply).expect("a picture");
        assert_eq!(shown.size(0).width.0, 1);
        assert!(picture_from_reply(&json!({"data": ""})).is_none());
        assert!(picture_from_reply(&json!({})).is_none());
    }
}
