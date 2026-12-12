use std::collections::{HashMap, HashSet};

use ardia_engine::{
    EngineEvent, EngineQuery, EngineTabId, EngineWindowId, GlobalCommand, PageMessage, TabAction,
    TabCommand,
};
use ardia_state::TabId;
use ardia_state::actions::Action;
use ardia_ui::host_data::HostTopics;
use ardia_ui::media::share::{AudioOffer, DisplayRequest, TabShare};
use serde_json::{Value, json};

use crate::coordinator::{AppCoordinator, ShellEffect};

const MAX_PENDING: usize = 16;

#[derive(Clone, Debug)]
struct Pending {
    view: DisplayRequest,
    frame: String,
    page_id: u32,
    page_url: String,
    webkit: bool,
    popup: Option<EngineTabId>,
}

#[derive(Clone, Copy, Debug)]
struct PopupOrigin {
    home: EngineWindowId,
    opener: Option<EngineTabId>,
}

#[derive(Debug, Default)]
pub struct ShareState {
    requests: HashMap<TabId, Pending>,
    popups: HashMap<EngineTabId, PopupOrigin>,
    pub shares: HashMap<TabId, TabShare>,
    picker_set: bool,
    native_picker: Option<bool>,
    capturing: HashSet<TabId>,
    previews: HashMap<TabId, (std::sync::Arc<gpui::Image>, std::time::Instant)>,
    previewing: HashSet<TabId>,
    preview_gen: u64,
}

pub const TAB_PREVIEW_REFRESH: std::time::Duration = std::time::Duration::from_millis(5000);
pub const TAB_PREVIEW_DEADLINE: std::time::Duration = std::time::Duration::from_millis(4000);
pub const TAB_PREVIEW_TTL: std::time::Duration = std::time::Duration::from_secs(60);
pub const MAX_TAB_PREVIEWS: usize = 64;
pub const MAX_TAB_PREVIEW_CEILING: usize = 256;

impl ShareState {
    pub(crate) fn preview_limit(open: Option<&ardia_state::BrowserState>) -> usize {
        open.map_or(MAX_TAB_PREVIEWS, |state| {
            MAX_TAB_PREVIEWS.max(state.tabs.len().min(MAX_TAB_PREVIEW_CEILING))
        })
    }

    pub(crate) fn forget_tab(&mut self, tab: &TabId) -> bool {
        self.previews.remove(tab);
        self.previewing.remove(tab);
        let had_request = self.requests.remove(tab).is_some();
        self.shares.remove(tab);
        self.capturing.remove(tab);
        had_request && self.clear_previews_if_idle()
    }

    pub(crate) fn prune_previews(
        &mut self,
        open: Option<&ardia_state::BrowserState>,
        now: std::time::Instant,
    ) {
        self.previews.retain(|tab, (_, at)| {
            now.saturating_duration_since(*at) < TAB_PREVIEW_TTL
                && open.is_none_or(|state| state.tab(tab.as_str()).is_some())
        });
    }

    pub(crate) fn store_preview(
        &mut self,
        tab: TabId,
        image: std::sync::Arc<gpui::Image>,
        open: Option<&ardia_state::BrowserState>,
        now: std::time::Instant,
    ) {
        self.prune_previews(open, now);
        if open.is_some_and(|state| state.tab(tab.as_str()).is_none()) {
            return;
        }
        if let Some((existing, at)) = self.previews.get_mut(&tab)
            && existing.id() == image.id()
            && existing.bytes == image.bytes
        {
            *at = now;
            return;
        }
        self.previews.insert(tab, (image, now));
        let limit = Self::preview_limit(open);
        while self.previews.len() > limit {
            let Some(oldest) = self
                .previews
                .iter()
                .min_by_key(|(_, (_, at))| *at)
                .map(|(key, _)| key.clone())
            else {
                break;
            };
            self.previews.remove(&oldest);
        }
    }

    pub(crate) fn admit_preview(
        &mut self,
        tab: &TabId,
        state: &ardia_state::BrowserState,
        now: std::time::Instant,
        priority: bool,
    ) -> (Option<std::sync::Arc<gpui::Image>>, Option<u64>) {
        self.prune_previews(Some(state), now);
        let known = self.previews.get(tab).cloned();
        let limit = Self::preview_limit(Some(state));
        let within_cap =
            priority || known.is_some() || self.previews.len() + self.previewing.len() < limit;
        let stale = within_cap
            && !self.previewing.contains(tab)
            && state.tab(tab.as_str()).is_some()
            && known
                .as_ref()
                .is_none_or(|(_, at)| now.saturating_duration_since(*at) >= TAB_PREVIEW_REFRESH);
        let capture_gen = stale.then(|| {
            self.previewing.insert(tab.clone());
            self.preview_gen
        });
        (known.map(|(image, _)| image), capture_gen)
    }

    pub(crate) fn complete_preview(
        &mut self,
        tab: TabId,
        generation: u64,
        image: Option<std::sync::Arc<gpui::Image>>,
        open: Option<&ardia_state::BrowserState>,
        now: std::time::Instant,
    ) -> bool {
        if self.preview_gen != generation {
            return false;
        }
        self.previewing.remove(&tab);
        if let Some(image) = image {
            self.store_preview(tab, image, open, now);
        }
        true
    }

    pub(crate) fn clear_previews_if_idle(&mut self) -> bool {
        if self.requests.is_empty() {
            self.previews.clear();
            self.previewing.clear();
            self.preview_gen = self.preview_gen.wrapping_add(1);
            true
        } else {
            false
        }
    }
}

pub fn audio_offer(message: &Value, support: &Value) -> Option<AudioOffer> {
    if message.get("audio").and_then(Value::as_bool) != Some(true) {
        return None;
    }
    let flag = |v: &Value, key: &str| v.get(key).and_then(Value::as_bool).unwrap_or(false);
    let system = flag(support, "system");
    let application = flag(support, "application");
    let window = match message.get("windowAudio").and_then(Value::as_str) {
        Some("window") if application => Some("application"),
        Some("window") if system => Some("system"),
        Some("system") if system => Some("system"),
        _ => None,
    };
    Some(AudioOffer {
        tab: true,
        screen: system && flag(message, "systemAudio"),
        window: window.map(str::to_owned),
    })
}

fn native_pick(source: &str) -> Option<bool> {
    use ardia_ui::media::share::{NATIVE_SCREEN_PICK, NATIVE_WINDOW_PICK};
    match source {
        NATIVE_WINDOW_PICK => Some(true),
        NATIVE_SCREEN_PICK => Some(false),
        _ => None,
    }
}

pub fn audio_for(offer: Option<&AudioOffer>, source: &str) -> Option<String> {
    let offer = offer?;
    if source.starts_with("screen:") {
        return offer.screen.then(|| "system".to_owned());
    }
    if source.starts_with("window:") {
        return offer.window.clone();
    }
    if source.starts_with("web-contents-media-stream://") {
        return offer.tab.then(|| "tab".to_owned());
    }
    None
}

fn origin_of(url: &str) -> String {
    url::Url::parse(url)
        .ok()
        .map(|u| u.origin().ascii_serialization())
        .filter(|o| o != "null")
        .unwrap_or_default()
}

fn without_fragment(url: &str) -> &str {
    url.split('#').next().unwrap_or(url)
}

fn display_id(data: &Value) -> Option<u32> {
    data.get("id")
        .and_then(Value::as_f64)
        .filter(|id| {
            id.is_finite() && *id >= 1.0 && *id <= f64::from(i32::MAX) && id.fract() == 0.0
        })
        .map(|id| id as u32)
}

impl AppCoordinator {
    pub(crate) fn note_share_event(&self, event: &EngineEvent) {
        match event {
            EngineEvent::PageMessage { tab, message } => match self.state_tab(*tab) {
                Some(listed) => self.share_page_message(&listed, None, message),
                None => self.popup_page_message(*tab, message),
            },
            EngineEvent::MediaAccessChanged { tab, access } => {
                if let Some(tab) = self.state_tab(*tab) {
                    self.capture_changed(&tab, access.screen);
                }
            }
            EngineEvent::UrlChanged { tab, url } => match self.state_tab(*tab) {
                Some(listed) => self.cancel_on_navigation(&listed),
                None => self.cancel_popup_request_on_navigation(*tab, url),
            },
            EngineEvent::TabWillClose { tab } => self.forget_share_popup(*tab),
            _ => {}
        }
    }

    pub(crate) fn note_share_popup(
        &self,
        popup: EngineTabId,
        home: EngineWindowId,
        opener: Option<EngineTabId>,
    ) {
        self.bridge
            .lock()
            .share
            .popups
            .insert(popup, PopupOrigin { home, opener });
    }

    fn forget_share_popup(&self, popup: EngineTabId) {
        let asked = {
            let mut bridge = self.bridge.lock();
            if bridge.share.popups.remove(&popup).is_none() {
                return;
            }
            let asked = bridge
                .share
                .requests
                .iter()
                .find(|(_, held)| held.popup == Some(popup))
                .map(|(tab, _)| tab.clone());
            asked.inspect(|tab| {
                bridge.share.requests.remove(tab);
            })
        };
        if asked.is_some() {
            self.signal.emit(HostTopics::PAGE);
        }
    }

    fn popup_target(&self, popup: EngineTabId) -> Option<TabId> {
        let origin = self.bridge.lock().share.popups.get(&popup).copied()?;
        origin
            .opener
            .and_then(|opener| self.state_tab(opener))
            .or_else(|| {
                let window = self.state_window(origin.home)?;
                let state = self.store.snapshot();
                state.active_tab(window.as_str()).map(|tab| tab.id.clone())
            })
    }

    fn popup_page_message(&self, popup: EngineTabId, message: &PageMessage) {
        if !self.bridge.lock().share.popups.contains_key(&popup) {
            return;
        }
        match self.popup_target(popup) {
            Some(target) => self.share_page_message(&target, Some(popup), message),
            None if message.kind == "displayMedia" => {
                if let Some(page_id) = message.data().as_ref().and_then(display_id) {
                    self.answer_engine_page(popup, &message.frame_id, page_id, None, false);
                }
            }
            None => {}
        }
    }

    fn cancel_popup_request_on_navigation(&self, popup: EngineTabId, url: &str) {
        let moved = self
            .bridge
            .lock()
            .share
            .requests
            .iter()
            .find(|(_, held)| {
                held.popup == Some(popup)
                    && without_fragment(url) != without_fragment(&held.page_url)
            })
            .map(|(tab, _)| tab.clone());
        if let Some(tab) = moved {
            self.answer_display_request(&tab, None, false);
        }
    }

    fn bring_forward(&self, tab: &TabId) {
        self.dispatch_quietly(Action::ActivateTab { tab: tab.clone() });
        if let Some(window) = self.window_of(tab) {
            self.dispatch_quietly(Action::FocusWindow {
                window: window.clone(),
            });
            self.effect(ShellEffect::FocusWindow { window });
        }
    }

    fn ensure_page_picker(&self) {
        if std::mem::replace(&mut self.bridge.lock().share.picker_set, true) {
            return;
        }
        if let Some(engine) = self.engine()
            && let Err(problem) =
                engine.global(GlobalCommand::SetPagesPickDisplayMedia { enabled: true })
        {
            log::debug!("pages couldn't take over the screen share picker: {problem}");
        }
    }

    fn call_engine_frame(&self, engine_tab: EngineTabId, frame: &str, kind: &str, json: String) {
        let Some(engine) = self.engine() else {
            return;
        };
        let command = if frame.is_empty() {
            TabCommand::CallPage {
                kind: kind.into(),
                json,
            }
        } else {
            TabCommand::CallFrame {
                frame: frame.into(),
                kind: kind.into(),
                json,
            }
        };
        if let Err(problem) = engine.tab_command(engine_tab, command) {
            log::debug!("{engine_tab} didn't take {kind}: {problem}");
        }
    }

    fn share_page_message(&self, tab: &TabId, popup: Option<EngineTabId>, message: &PageMessage) {
        match message.kind.as_str() {
            "displayMediaHello" => {
                self.ensure_page_picker();
                let Some(page) = popup.or_else(|| self.engine_tab(tab)) else {
                    return;
                };
                self.call_engine_frame(
                    page,
                    &message.frame_id,
                    "config",
                    json!({ "displayMediaPicker": true }).to_string(),
                );
            }
            "displayMedia" => {
                self.ensure_page_picker();
                let Some(data) = message.data() else {
                    return;
                };
                let Some(page_id) = display_id(&data) else {
                    return;
                };
                let Some(sender) = message.origin.clone().filter(|o| !o.is_empty()) else {
                    return;
                };
                let support = self
                    .engine()
                    .and_then(|engine| engine.query(EngineQuery::DesktopCaptureAudio).ok())
                    .unwrap_or(Value::Null);
                let page_url = match popup {
                    Some(popup) => self
                        .engine()
                        .and_then(|engine| engine.tab_info(popup).ok())
                        .map(|info| info.url),
                    None => self
                        .store
                        .snapshot()
                        .tab(tab.as_str())
                        .map(|t| t.url.clone()),
                }
                .unwrap_or_default();
                let page_origin = Some(origin_of(&page_url))
                    .filter(|o| !o.is_empty())
                    .unwrap_or_else(|| sender.clone());
                let taken = popup.is_some()
                    && self
                        .bridge
                        .lock()
                        .share
                        .requests
                        .get(tab)
                        .is_some_and(|held| held.popup != popup);
                if let (true, Some(popup)) = (taken, popup) {
                    self.answer_engine_page(popup, &message.frame_id, page_id, None, false);
                    return;
                }
                let stale = {
                    let mut bridge = self.bridge.lock();
                    if bridge.share.requests.len() >= MAX_PENDING
                        && !bridge.share.requests.contains_key(tab)
                    {
                        return;
                    }
                    let request = Pending {
                        view: DisplayRequest {
                            id: uuid::Uuid::new_v4().to_string(),
                            origin: page_origin,
                            frame_origin: sender,
                            audio: audio_offer(&data, &support),
                            controller: data.get("controller").and_then(Value::as_bool)
                                == Some(true),
                        },
                        frame: message.frame_id.clone(),
                        page_id,
                        page_url,
                        webkit: false,
                        popup,
                    };
                    bridge.share.requests.insert(tab.clone(), request)
                };
                if let Some(stale) = stale {
                    self.answer_page(tab, &stale, None, false);
                }
                if popup.is_some() {
                    self.bring_forward(tab);
                }
                self.signal.emit(HostTopics::PAGE);
            }
            _ => {}
        }
    }

    #[cfg(target_os = "macos")]
    pub(crate) fn webkit_display_request(&self, tab: &TabId, origin: String, frame_origin: String) {
        let request = Pending {
            view: DisplayRequest {
                id: uuid::Uuid::new_v4().to_string(),
                origin,
                frame_origin,
                audio: None,
                controller: false,
            },
            frame: String::new(),
            page_id: 0,
            page_url: String::new(),
            webkit: true,
            popup: None,
        };
        let stale = self
            .bridge
            .lock()
            .share
            .requests
            .insert(tab.clone(), request);
        if let Some(stale) = stale {
            self.answer_page(tab, &stale, None, false);
        }
        self.signal.emit(HostTopics::PAGE);
    }

    #[cfg(any(test, target_os = "macos"))]
    pub(crate) fn forget_webkit_display_request(&self, tab: &TabId) {
        let mut bridge = self.bridge.lock();
        if bridge.share.requests.get(tab).is_some_and(|r| r.webkit) {
            bridge.share.requests.remove(tab);
            let idle = bridge.share.clear_previews_if_idle();
            drop(bridge);
            if idle {
                crate::screen_capture::clear_thumbs();
            }
            self.signal.emit(HostTopics::PAGE);
        }
    }

    fn answer_page(&self, tab: &TabId, request: &Pending, source: Option<&str>, audio: bool) {
        if request.webkit {
            crate::webkit::permissions::answer_display(tab, source);
            return;
        }
        if let Some(page) = request.popup.or_else(|| self.engine_tab(tab)) {
            self.answer_engine_page(page, &request.frame, request.page_id, source, audio);
        }
    }

    fn answer_engine_page(
        &self,
        page: EngineTabId,
        frame: &str,
        page_id: u32,
        source: Option<&str>,
        audio: bool,
    ) {
        self.call_engine_frame(
            page,
            frame,
            "displayMedia",
            json!({ "id": page_id, "sourceId": source, "audio": audio }).to_string(),
        );
    }

    pub(crate) fn tab_preview_for(
        &self,
        tab: &TabId,
        priority: bool,
    ) -> Option<std::sync::Arc<gpui::Image>> {
        let state = self.store.snapshot();
        let now = std::time::Instant::now();
        let (known, capture_gen) = self
            .bridge
            .lock()
            .share
            .admit_preview(tab, &state, now, priority);
        if let Some(generation) = capture_gen {
            self.capture_tab_preview(tab.clone(), generation);
        }
        known
    }

    fn capture_tab_preview(&self, tab: TabId, generation: u64) {
        let (Some(engine_tab), Some(engine)) = (self.engine_tab(&tab), self.engine()) else {
            let mut bridge = self.bridge.lock();
            if bridge.share.preview_gen == generation {
                bridge.share.previewing.remove(&tab);
            }
            return;
        };
        let reply = engine.devtools_call(
            engine_tab,
            "Page.captureScreenshot",
            Some(json!({ "format": "jpeg", "quality": 70, "optimizeForSpeed": true })),
            TAB_PREVIEW_DEADLINE,
        );
        let me = self.weak();
        self.spawn(async move {
            let answer = reply.await;
            let Some(me) = me.upgrade() else {
                return;
            };
            let image = answer
                .ok()
                .and_then(|value| value.get("data").and_then(Value::as_str).map(str::to_owned))
                .and_then(|data| {
                    use base64::Engine as _;
                    base64::engine::general_purpose::STANDARD.decode(data).ok()
                })
                .map(|bytes| {
                    std::sync::Arc::new(gpui::Image::from_bytes(gpui::ImageFormat::Jpeg, bytes))
                });
            let updated = {
                let state = me.store.snapshot();
                let mut bridge = me.bridge.lock();
                bridge.share.complete_preview(
                    tab,
                    generation,
                    image,
                    Some(&state),
                    std::time::Instant::now(),
                )
            };
            if updated {
                me.signal.emit(HostTopics::PAGE);
            }
        });
    }

    pub(crate) fn display_request_for(&self, tab: &TabId) -> Option<DisplayRequest> {
        self.bridge
            .lock()
            .share
            .requests
            .get(tab)
            .map(|p| p.view.clone())
    }

    pub(crate) fn answer_display_request(
        &self,
        tab: &TabId,
        source: Option<String>,
        share_audio: bool,
    ) {
        let (request, idle) = {
            let mut bridge = self.bridge.lock();
            let Some(request) = bridge.share.requests.remove(tab) else {
                return;
            };
            let idle = bridge.share.clear_previews_if_idle();
            (request, idle)
        };
        if idle {
            crate::screen_capture::clear_thumbs();
        }
        let source = source
            .filter(|s| !s.is_empty())
            .filter(|s| crate::screen_capture::may_capture(s));
        if let Some(window) = source.as_deref().and_then(native_pick) {
            self.pick_natively(tab.clone(), request, window, share_audio);
            return;
        }
        self.answer_with(tab, request, source, share_audio);
    }

    pub(crate) fn native_display_picker(&self, tab: &TabId) -> bool {
        let (webkit, cached) = {
            let bridge = self.bridge.lock();
            (
                bridge.share.requests.get(tab).is_some_and(|p| p.webkit),
                bridge.share.native_picker,
            )
        };
        if webkit {
            return false;
        }
        if let Some(available) = cached {
            return available;
        }
        let Some(engine) = self.engine() else {
            return false;
        };
        let available = engine
            .query(EngineQuery::NativeDisplayPicker)
            .ok()
            .and_then(|value| value.as_bool())
            .unwrap_or(false);
        self.bridge.lock().share.native_picker = Some(available);
        available
    }

    fn asking_page(&self, tab: &TabId, request: &Pending) -> Option<EngineTabId> {
        request.popup.or_else(|| self.engine_tab(tab))
    }

    fn committed_documents(&self, tab: &TabId, request: &Pending) -> Option<i32> {
        let engine_tab = self.asking_page(tab, request)?;
        let info = self.engine()?.tab_info(engine_tab).ok()?;
        Some(info.committed_document_count)
    }

    fn request_still_open(&self, tab: &TabId, request: &Pending, documents: Option<i32>) -> bool {
        if self.committed_documents(tab, request) != documents {
            return false;
        }
        let shown_url = match request.popup {
            Some(popup) => self
                .engine()
                .and_then(|engine| engine.tab_info(popup).ok())
                .map(|info| info.url),
            None => self
                .store
                .snapshot()
                .tab(tab.as_str())
                .map(|shown| shown.url.clone()),
        };
        let on_request_page = shown_url
            .is_some_and(|url| without_fragment(&url) == without_fragment(&request.page_url));
        on_request_page
            && (request.frame.is_empty()
                || self.frame_alive(self.asking_page(tab, request), &request.frame))
    }

    fn frame_alive(&self, engine_tab: Option<EngineTabId>, frame: &str) -> bool {
        let (Some(engine_tab), Some(engine)) = (engine_tab, self.engine()) else {
            return false;
        };
        engine
            .tab_action(
                engine_tab,
                TabAction::HasLiveFrame {
                    frame: frame.to_owned(),
                },
            )
            .unwrap_or(false)
    }

    fn pick_natively(&self, tab: TabId, request: Pending, window: bool, share_audio: bool) {
        let Some(engine) = self.engine().filter(|_| !request.webkit) else {
            self.answer_with(&tab, request, None, false);
            return;
        };
        let consent = crate::counted::token();
        let documents = self.committed_documents(&tab, &request);
        let reply = engine.pick_native_display_source(window);
        self.signal.emit(HostTopics::PAGE);
        let me = self.weak();
        self.spawn(async move {
            let picked = reply.await.ok().flatten();
            let Some(me) = me.upgrade() else {
                if let Some(source_id) = picked {
                    let _ = engine.global(GlobalCommand::CloseNativeDisplaySource { source_id });
                }
                return;
            };
            if !me.request_still_open(&tab, &request, documents) {
                if let Some(source_id) = picked {
                    let _ = engine.global(GlobalCommand::CloseNativeDisplaySource { source_id });
                }
                me.answer_with(&tab, request, None, false);
                return;
            }
            if picked.is_some() {
                ardia_telemetry::counts::add_for(
                    consent.as_ref(),
                    if window {
                        "shares_picked_window"
                    } else {
                        "shares_picked_screen"
                    },
                    1,
                );
                if request.view.controller {
                    ardia_telemetry::counts::add_for(
                        consent.as_ref(),
                        "shares_with_capture_controller",
                        1,
                    );
                }
            }
            me.answer_with(&tab, request, picked, share_audio);
        });
    }

    fn answer_with(
        &self,
        tab: &TabId,
        request: Pending,
        source: Option<String>,
        share_audio: bool,
    ) {
        let audio = source
            .as_deref()
            .filter(|_| share_audio)
            .and_then(|s| audio_for(request.view.audio.as_ref(), s));
        if let (false, Some(source), Some(engine_tab), Some(engine)) = (
            request.webkit,
            source.as_deref(),
            self.asking_page(tab, &request),
            self.engine(),
        ) {
            let frame = (!request.frame.is_empty()).then_some(request.frame.as_str());
            if let Err(problem) = engine.allow_desktop_capture(
                source,
                engine_tab,
                frame,
                Some(&request.view.frame_origin),
                audio.as_deref(),
            ) {
                log::warn!("{tab} couldn't capture {source}: {problem}");
            }
        }
        self.answer_page(tab, &request, source.as_deref(), audio.is_some());
        self.signal.emit(HostTopics::PAGE);
    }

    pub(crate) fn share_tab_with(&self, tab: &TabId, shared: &TabId, audio: bool) {
        let Some((origin, webkit, popup)) = self
            .bridge
            .lock()
            .share
            .requests
            .get(tab)
            .map(|p| (p.view.origin.clone(), p.webkit, p.popup.is_some()))
        else {
            return;
        };
        if webkit {
            ardia_telemetry::counts::count("webkit_tab_shares_refused");
            self.answer_display_request(tab, None, false);
            return;
        }
        let source = self
            .engine_tab(shared)
            .and_then(|engine_tab| self.engine()?.tab_info(engine_tab).ok())
            .and_then(|info| info.media_capture_source_id);
        if source.is_some() && !popup {
            self.bridge.lock().share.shares.insert(
                tab.clone(),
                TabShare {
                    captured: shared.clone(),
                    origin,
                    dismissed: HashSet::new(),
                },
            );
        }
        self.answer_display_request(tab, source, audio);
    }

    fn cancel_on_navigation(&self, tab: &TabId) {
        let url = self
            .store
            .snapshot()
            .tab(tab.as_str())
            .map(|t| t.url.clone());
        let moved = self.bridge.lock().share.requests.get(tab).is_some_and(|p| {
            p.popup.is_none()
                && url
                    .as_deref()
                    .is_some_and(|u| without_fragment(u) != without_fragment(&p.page_url))
        });
        if moved {
            self.answer_display_request(tab, None, false);
        }
    }

    fn capture_changed(&self, tab: &TabId, screen: bool) {
        let ended = {
            let mut bridge = self.bridge.lock();
            if screen {
                bridge.share.capturing.insert(tab.clone());
                false
            } else {
                bridge.share.capturing.remove(tab) && bridge.share.shares.contains_key(tab)
            }
        };
        if ended {
            let tab = tab.clone();
            self.share_after(std::time::Duration::from_millis(1500), move |me| {
                let gone = {
                    let mut bridge = me.bridge.lock();
                    let still = bridge.share.capturing.contains(&tab);
                    !still && bridge.share.shares.remove(&tab).is_some()
                };
                if gone {
                    me.signal.emit(HostTopics::PAGE);
                }
            });
        }
        self.signal.emit(HostTopics::PAGE);
    }

    fn share_after(
        &self,
        delay: std::time::Duration,
        job: impl FnOnce(&AppCoordinator) + Send + 'static,
    ) {
        self.later_under("ardia-share-timer", crate::counted::token(), delay, job);
    }

    pub(crate) fn share_bar_for(&self, tab: &TabId) -> Option<(TabId, TabShare)> {
        let state = self.store.snapshot();
        let viewed = state.tab(tab.as_str())?;
        let shareable = viewed.url.starts_with("http:")
            || viewed.url.starts_with("https:")
            || viewed.url.starts_with("file:");
        if !shareable {
            return None;
        }
        let engine_profile = |profile: &ardia_state::ProfileId| state.engine_profile(profile);
        let bridge = self.bridge.lock();
        bridge
            .share
            .shares
            .iter()
            .filter(|(capturer, share)| {
                bridge.share.capturing.contains(*capturer) && !share.dismissed.contains(tab)
            })
            .find(|(capturer, _)| {
                state.tab(capturer.as_str()).is_some_and(|owner| {
                    engine_profile(&owner.profile_id) == engine_profile(&viewed.profile_id)
                })
            })
            .map(|(capturer, share)| (capturer.clone(), share.clone()))
    }

    pub(crate) fn stop_sharing(&self, capturer: &TabId) {
        if let (Some(engine_tab), Some(engine)) = (self.engine_tab(capturer), self.engine())
            && let Err(problem) = engine.tab_action(engine_tab, TabAction::StopCapture)
        {
            log::debug!("{capturer} didn't stop capturing: {problem}");
        }
    }

    pub(crate) fn share_instead(&self, capturer: &TabId, tab: &TabId) {
        let (Some(target), Some(capturing), Some(engine)) = (
            self.engine_tab(tab),
            self.engine_tab(capturer),
            self.engine(),
        ) else {
            return;
        };
        if engine.share_tab_instead(target, capturing).unwrap_or(false) {
            if let Some(share) = self.bridge.lock().share.shares.get_mut(capturer) {
                share.captured = tab.clone();
                share.dismissed.clear();
            }
            self.signal.emit(HostTopics::PAGE);
        }
    }

    pub(crate) fn dismiss_share_bar(&self, capturer: &TabId, tab: &TabId) {
        if let Some(share) = self.bridge.lock().share.shares.get_mut(capturer) {
            share.dismissed.insert(tab.clone());
        }
        self.signal.emit(HostTopics::PAGE);
    }

    pub(crate) fn shared_tab(&self, tab: &TabId) -> bool {
        let bridge = self.bridge.lock();
        bridge.share.shares.iter().any(|(capturer, share)| {
            &share.captured == tab && bridge.share.capturing.contains(capturer)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn audio_offers_follow_what_the_engine_can_capture() {
        let support = json!({ "system": true, "application": false });
        let offer = audio_offer(
            &json!({ "audio": true, "systemAudio": true, "windowAudio": "window" }),
            &support,
        )
        .unwrap();
        assert!(offer.tab && offer.screen);
        assert_eq!(offer.window.as_deref(), Some("system"));
        assert!(audio_offer(&json!({ "audio": false }), &support).is_none());
        let no_system =
            audio_offer(&json!({ "audio": true, "systemAudio": true }), &json!({})).unwrap();
        assert!(!no_system.screen && no_system.window.is_none());
        assert_eq!(
            audio_for(Some(&offer), "screen:1:0").as_deref(),
            Some("system")
        );
        assert_eq!(
            audio_for(Some(&offer), "web-contents-media-stream://1:2").as_deref(),
            Some("tab")
        );
        assert_eq!(audio_for(None, "screen:1:0"), None);
        assert_eq!(
            audio_for(Some(&offer), ardia_ui::media::share::NATIVE_SCREEN_PICK).as_deref(),
            Some("system")
        );
        assert_eq!(
            audio_for(Some(&offer), "window:7:0:s").as_deref(),
            Some("system")
        );
        assert_eq!(
            native_pick(ardia_ui::media::share::NATIVE_WINDOW_PICK),
            Some(true)
        );
        assert_eq!(
            native_pick(ardia_ui::media::share::NATIVE_SCREEN_PICK),
            Some(false)
        );
        assert_eq!(native_pick("screen:1:0"), None);
    }

    fn share_test_app() -> (
        std::sync::Arc<AppCoordinator>,
        std::sync::Arc<ardia_engine::MockBrowserEngine>,
        TabId,
    ) {
        let store = std::sync::Arc::new(ardia_state::BrowserStore::in_memory(
            ardia_state::BrowserState::from_session(
                ardia_state::persistence::session::SessionData::fresh(
                    ardia_state::persistence::session::LoadOptions::default(),
                ),
                1_795_000_000_000,
            ),
            ardia_state::ids::IdGen::with_launch("shares"),
        ));
        let engine = std::sync::Arc::new(ardia_engine::MockBrowserEngine::started());
        let shared: std::sync::Arc<dyn ardia_engine::BrowserEngine> = engine.clone();
        let app = AppCoordinator::new(store, shared, crate::CoordinatorConfig::default());
        app.set_waker(|| {});
        app.start();
        pump_share(&app);
        let tab = app
            .store
            .snapshot()
            .tabs
            .keys()
            .next()
            .cloned()
            .expect("initial tab");
        app.dispatch_quietly(ardia_state::actions::Action::UpdatePage {
            tab: tab.clone(),
            update: ardia_state::PageUpdate {
                url: Some("https://meet.example/call".into()),
                ..Default::default()
            },
        });
        (app, engine, tab)
    }

    fn pump_share(app: &AppCoordinator) {
        for _ in 0..24 {
            if app.pump().rounds == 0 && app.poll_parked() == 0 {
                break;
            }
        }
    }

    fn send_display_request(app: &AppCoordinator, tab: &TabId, id: u32) {
        app.note_share_event(&EngineEvent::PageMessage {
            tab: app.engine_tab(tab).expect("the tab's page"),
            message: PageMessage {
                kind: "displayMedia".into(),
                json: json!({
                    "id": id,
                    "audio": true,
                    "systemAudio": true,
                    "windowAudio": "window",
                    "controller": true
                })
                .to_string(),
                frame_id: "frame-1".into(),
                origin: Some("https://meet.example".into()),
                main_frame: true,
            },
        });
    }

    #[test]
    fn native_pick_grants_and_answers_on_pick_and_cancels_cleanly() {
        let (app, engine, tab) = share_test_app();
        engine.set_native_display_picker(true);
        send_display_request(&app, &tab, 1);
        assert!(app.native_display_picker(&tab));

        engine.push_native_display_pick(Some("window:42:0:s".into()));
        app.answer_display_request(
            &tab,
            Some(ardia_ui::media::share::NATIVE_WINDOW_PICK.into()),
            false,
        );
        pump_share(&app);
        let calls = engine.calls();
        assert!(calls.iter().any(|call| matches!(
            call,
            ardia_engine::mock::MockCall::PickNativeDisplaySource { window: true }
        )));
        assert!(calls.iter().any(|call| matches!(
            call,
            ardia_engine::mock::MockCall::Global(GlobalCommand::AllowDesktopCapture {
                source_id,
                ..
            }) if source_id == "window:42:0:s"
        )));

        send_display_request(&app, &tab, 2);
        engine.push_native_display_pick(None);
        app.answer_display_request(
            &tab,
            Some(ardia_ui::media::share::NATIVE_SCREEN_PICK.into()),
            false,
        );
        pump_share(&app);
        let grants = engine
            .calls()
            .into_iter()
            .filter(|call| {
                matches!(
                    call,
                    ardia_engine::mock::MockCall::Global(GlobalCommand::AllowDesktopCapture { .. })
                )
            })
            .count();
        assert_eq!(grants, 1);
    }

    #[test]
    fn native_pick_closes_session_without_grant_when_requesting_frame_is_gone() {
        let (app, engine, tab) = share_test_app();
        engine.set_native_display_picker(true);
        engine.hold_native_display_picks(true);
        send_display_request(&app, &tab, 8);
        app.answer_display_request(
            &tab,
            Some(ardia_ui::media::share::NATIVE_SCREEN_PICK.into()),
            false,
        );
        engine.remove_frame("frame-1");
        assert!(engine.finish_native_display_pick(Some("screen:3:0:s".into())));
        pump_share(&app);
        let calls = engine.calls();
        assert!(calls.iter().any(|call| matches!(
            call,
            ardia_engine::mock::MockCall::Global(GlobalCommand::CloseNativeDisplaySource { source_id })
                if source_id == "screen:3:0:s"
        )));
        assert!(!calls.iter().any(|call| matches!(
            call,
            ardia_engine::mock::MockCall::Global(GlobalCommand::AllowDesktopCapture { .. })
        )));
    }

    #[test]
    fn native_pick_closes_session_without_grant_when_tab_navigates_away_and_back() {
        let (app, engine, tab) = share_test_app();
        let engine_tab = app.engine_tab(&tab).expect("engine tab");
        let load = |url: &str| {
            ardia_engine::BrowserEngine::tab_command(
                engine.as_ref(),
                engine_tab,
                TabCommand::LoadUrl {
                    url: url.into(),
                    user_initiated: true,
                },
            )
            .expect("load");
            pump_share(&app);
        };
        load("https://meet.example/call");
        engine.set_native_display_picker(true);
        engine.hold_native_display_picks(true);
        send_display_request(&app, &tab, 9);
        app.answer_display_request(
            &tab,
            Some(ardia_ui::media::share::NATIVE_WINDOW_PICK.into()),
            false,
        );
        load("https://other.example/next");
        load("https://meet.example/call");
        assert_eq!(
            app.store
                .snapshot()
                .tab(tab.as_str())
                .map(|t| t.url.clone()),
            Some("https://meet.example/call".into())
        );
        assert!(engine.finish_native_display_pick(Some("window:77:0:s".into())));
        pump_share(&app);
        let calls = engine.calls();
        assert!(calls.iter().any(|call| matches!(
            call,
            ardia_engine::mock::MockCall::Global(GlobalCommand::CloseNativeDisplaySource { source_id })
                if source_id == "window:77:0:s"
        )));
        assert!(!calls.iter().any(|call| matches!(
            call,
            ardia_engine::mock::MockCall::Global(GlobalCommand::AllowDesktopCapture { .. })
        )));
    }

    #[test]
    fn native_pick_closes_session_without_grant_when_tab_navigates() {
        let (app, engine, tab) = share_test_app();
        engine.set_native_display_picker(true);
        engine.hold_native_display_picks(true);
        send_display_request(&app, &tab, 7);
        app.answer_display_request(
            &tab,
            Some(ardia_ui::media::share::NATIVE_WINDOW_PICK.into()),
            false,
        );
        app.dispatch_quietly(ardia_state::actions::Action::UpdatePage {
            tab,
            update: ardia_state::PageUpdate {
                url: Some("https://other.example/next".into()),
                ..Default::default()
            },
        });
        assert!(engine.finish_native_display_pick(Some("window:99:0:s".into())));
        pump_share(&app);
        let calls = engine.calls();
        assert!(calls.iter().any(|call| matches!(
            call,
            ardia_engine::mock::MockCall::Global(GlobalCommand::CloseNativeDisplaySource { source_id })
                if source_id == "window:99:0:s"
        )));
        assert!(!calls.iter().any(|call| matches!(
            call,
            ardia_engine::mock::MockCall::Global(GlobalCommand::AllowDesktopCapture { .. })
        )));
    }

    #[test]
    fn a_prioritized_tab_gets_a_preview_when_the_picker_is_past_its_cap() {
        let (app, _engine, _tab) = share_test_app();
        let window = app
            .store()
            .snapshot()
            .windows
            .keys()
            .next()
            .cloned()
            .expect("win");
        while app.store().snapshot().tabs.len() <= MAX_TAB_PREVIEW_CEILING + 4 {
            let _ = app.store().dispatch(ardia_state::Action::NewTab {
                window: window.clone(),
                tab: ardia_state::actions::NewTab::default(),
            });
        }
        let state = app.store().snapshot();
        let mut tabs: Vec<TabId> = state.tabs.keys().cloned().collect();
        tabs.sort_by(|a, b| a.as_str().cmp(b.as_str()));
        let mut share = ShareState::default();
        let start = std::time::Instant::now();
        let image = |b: u8| {
            std::sync::Arc::new(gpui::Image::from_bytes(
                gpui::ImageFormat::Jpeg,
                vec![b, 7, 7],
            ))
        };
        for (i, tab) in tabs.iter().take(MAX_TAB_PREVIEW_CEILING).enumerate() {
            let (_, generation) = share.admit_preview(tab, &state, start, false);
            let generation = generation.expect("room below the cap");
            assert!(share.complete_preview(
                tab.clone(),
                generation,
                Some(image((i % 250) as u8)),
                Some(&state),
                start + std::time::Duration::from_millis(i as u64),
            ));
        }
        assert_eq!(share.previews.len(), MAX_TAB_PREVIEW_CEILING);

        let later = tabs[MAX_TAB_PREVIEW_CEILING + 2].clone();
        let now = start + std::time::Duration::from_secs(1);
        assert_eq!(
            share.admit_preview(&later, &state, now, false),
            (None, None)
        );
        let (known, generation) = share.admit_preview(&later, &state, now, true);
        assert!(known.is_none());
        let generation = generation.expect("a selected tab past the cap still asks for a preview");
        assert!(share.complete_preview(
            later.clone(),
            generation,
            Some(image(251)),
            Some(&state),
            now,
        ));
        assert_eq!(share.previews.len(), MAX_TAB_PREVIEW_CEILING);
        assert!(share.previews.contains_key(&later));
        assert!(!share.previews.contains_key(&tabs[0]));
        let (known, generation) = share.admit_preview(&later, &state, now, true);
        assert!(known.is_some());
        assert_eq!(generation, None);
    }

    #[test]
    fn tab_previews_prune_closed_expired_and_excess_entries_and_reuse_identical_bytes() {
        let mut share = ShareState::default();
        let start = std::time::Instant::now();
        let make = |b: u8| {
            std::sync::Arc::new(gpui::Image::from_bytes(
                gpui::ImageFormat::Jpeg,
                vec![b, 2, 3],
            ))
        };
        for i in 0..(MAX_TAB_PREVIEWS + 8) {
            share.store_preview(
                TabId::from(format!("tab-{i}")),
                make((i % 250) as u8),
                None,
                start + std::time::Duration::from_millis(i as u64),
            );
        }
        assert_eq!(share.previews.len(), MAX_TAB_PREVIEWS);
        assert!(!share.previews.contains_key(&TabId::from("tab-0")));

        let kept = TabId::from(format!("tab-{}", MAX_TAB_PREVIEWS + 4));
        let before = std::sync::Arc::clone(&share.previews.get(&kept).expect("kept").0);
        share.store_preview(
            kept.clone(),
            make(((MAX_TAB_PREVIEWS + 4) % 250) as u8),
            None,
            start + std::time::Duration::from_secs(6),
        );
        let after = std::sync::Arc::clone(&share.previews.get(&kept).expect("still kept").0);
        assert!(std::sync::Arc::ptr_eq(&before, &after));

        let requester = TabId::from("tab-req");
        share.requests.insert(
            requester.clone(),
            Pending {
                view: DisplayRequest {
                    id: "req-1".into(),
                    origin: "https://meet.example".into(),
                    frame_origin: "https://meet.example".into(),
                    audio: None,
                    controller: false,
                },
                frame: String::new(),
                page_id: 1,
                page_url: "https://meet.example".into(),
                webkit: false,
            },
        );
        assert!(!share.forget_tab(&kept));
        assert!(!share.previews.contains_key(&kept));
        assert!(!share.previews.is_empty());

        assert!(share.forget_tab(&requester));
        assert!(!share.requests.contains_key(&requester));
        assert!(share.previews.is_empty());

        share.store_preview(TabId::from("tab-ttl"), make(99), None, start);
        share.prune_previews(
            None,
            start + TAB_PREVIEW_TTL + std::time::Duration::from_secs(10),
        );
        assert!(share.previews.is_empty());

        let (app, _engine, _tab) = share_test_app();
        let window = app
            .store()
            .snapshot()
            .windows
            .keys()
            .next()
            .cloned()
            .expect("win");
        for _ in 0..70 {
            let _ = app.store().dispatch(ardia_state::Action::NewTab {
                window: window.clone(),
                tab: ardia_state::actions::NewTab::default(),
            });
        }
        let open_state = app.store().snapshot();
        assert!(open_state.tabs.len() >= 70);
        let tabs: Vec<TabId> = open_state.tabs.keys().cloned().collect();
        for (i, tab) in tabs.iter().enumerate() {
            share.store_preview(
                tab.clone(),
                make((i % 250) as u8),
                Some(&open_state),
                start + std::time::Duration::from_millis(i as u64),
            );
        }
        assert_eq!(
            share.previews.len(),
            open_state.tabs.len(),
            "a 70-tab picker must retain all active tab previews without thrashing"
        );

        let stale_gen = share.preview_gen;
        let first_tab = tabs[0].clone();
        share.previewing.insert(first_tab.clone());
        assert!(share.clear_previews_if_idle());
        assert!(share.previews.is_empty());
        assert!(!share.complete_preview(
            first_tab,
            stale_gen,
            Some(make(9)),
            Some(&open_state),
            start + std::time::Duration::from_secs(1),
        ));
        assert!(
            share.previews.is_empty(),
            "late capture from before dismissal must not refill the cleared cache"
        );
    }

    fn huddle_popup(
        app: &AppCoordinator,
        engine: &ardia_engine::MockBrowserEngine,
        opener: &TabId,
    ) -> ardia_engine::EngineTabId {
        let home = app
            .engine_window(&app.window_of(opener).expect("the opener's window"))
            .expect("the opener's engine window");
        let opener_page = app.engine_tab(opener).expect("the opener's page");
        let popup = engine
            .simulate_link_tab(home, opener_page, "popup")
            .expect("a popup");
        pump_share(app);
        load_popup(app, engine, popup, "https://huddle.example/room");
        popup
    }

    fn load_popup(
        app: &AppCoordinator,
        engine: &ardia_engine::MockBrowserEngine,
        popup: ardia_engine::EngineTabId,
        url: &str,
    ) {
        ardia_engine::BrowserEngine::tab_command(
            engine,
            popup,
            TabCommand::LoadUrl {
                url: url.into(),
                user_initiated: false,
            },
        )
        .expect("load");
        pump_share(app);
    }

    fn popup_asks_to_share(
        app: &AppCoordinator,
        engine: &ardia_engine::MockBrowserEngine,
        popup: ardia_engine::EngineTabId,
        id: u32,
    ) {
        engine.emit(EngineEvent::PageMessage {
            tab: popup,
            message: PageMessage {
                kind: "displayMedia".into(),
                json: json!({
                    "id": id,
                    "audio": false,
                    "systemAudio": false,
                    "windowAudio": "system",
                    "controller": false
                })
                .to_string(),
                frame_id: "popup-frame".into(),
                origin: Some("https://huddle.example".into()),
                main_frame: true,
            },
        });
        pump_share(app);
    }

    fn answers_to(
        engine: &ardia_engine::MockBrowserEngine,
        popup: ardia_engine::EngineTabId,
    ) -> Vec<Value> {
        engine
            .calls()
            .into_iter()
            .filter_map(|call| match call {
                ardia_engine::mock::MockCall::Tab(
                    tab,
                    TabCommand::CallFrame { frame, kind, json },
                ) if tab == popup && frame == "popup-frame" && kind == "displayMedia" => {
                    serde_json::from_str(&json).ok()
                }
                _ => None,
            })
            .collect()
    }

    #[test]
    fn a_popup_windows_share_request_gets_the_picker_in_its_home_window_and_the_answer_in_the_popup()
     {
        let (app, engine, tab) = share_test_app();
        let popup = huddle_popup(&app, &engine, &tab);
        assert!(
            app.state_tab(popup).is_none(),
            "a popup window isn't listed"
        );
        let _ = app.take_effects();

        popup_asks_to_share(&app, &engine, popup, 3);
        let request = app
            .display_request_for(&tab)
            .expect("the window that opened the popup shows the picker");
        assert_eq!(request.origin, "https://huddle.example");
        assert!(
            app.take_effects().iter().any(|effect| matches!(
                effect,
                crate::coordinator::ShellEffect::FocusWindow { window }
                    if Some(window) == app.window_of(&tab).as_ref()
            )),
            "the window with the picker comes forward"
        );
        assert!(answers_to(&engine, popup).is_empty());

        app.answer_display_request(&tab, Some("screen:1:0".into()), false);
        pump_share(&app);
        assert!(app.display_request_for(&tab).is_none());
        let popup_page = engine.calls().into_iter().any(|call| {
            matches!(
                call,
                ardia_engine::mock::MockCall::Global(GlobalCommand::AllowDesktopCapture {
                    source_id,
                    tab: granted,
                    ..
                }) if source_id == "screen:1:0" && granted == popup
            )
        });
        assert!(popup_page, "the grant goes to the popup's page");
        assert_eq!(
            answers_to(&engine, popup),
            vec![json!({ "id": 3, "sourceId": "screen:1:0", "audio": false })]
        );
        let opener_page = app.engine_tab(&tab).expect("the opener's page");
        assert!(!engine.calls().into_iter().any(|call| matches!(
            call,
            ardia_engine::mock::MockCall::Tab(tab, TabCommand::CallFrame { kind, .. })
                if tab == opener_page && kind == "displayMedia"
        )));
    }

    #[test]
    fn a_popup_windows_share_request_ends_when_it_navigates_or_closes() {
        let (app, engine, tab) = share_test_app();
        let popup = huddle_popup(&app, &engine, &tab);

        popup_asks_to_share(&app, &engine, popup, 4);
        assert!(app.display_request_for(&tab).is_some());
        load_popup(&app, &engine, popup, "https://huddle.example/left");
        assert!(app.display_request_for(&tab).is_none());
        assert_eq!(
            answers_to(&engine, popup),
            vec![json!({ "id": 4, "sourceId": null, "audio": false })]
        );

        popup_asks_to_share(&app, &engine, popup, 5);
        assert!(app.display_request_for(&tab).is_some());
        engine.emit(EngineEvent::TabWillClose { tab: popup });
        pump_share(&app);
        assert!(app.display_request_for(&tab).is_none());
        assert_eq!(answers_to(&engine, popup).len(), 1);
    }

    #[test]
    fn a_popup_windows_share_request_is_refused_not_left_pending_when_nothing_can_show_it() {
        let (app, engine, tab) = share_test_app();
        let popup = huddle_popup(&app, &engine, &tab);
        let home = app
            .engine_window(&app.window_of(&tab).expect("the opener's window"))
            .expect("the opener's engine window");
        let opener_page = app.engine_tab(&tab).expect("the opener's page");
        {
            let mut bridge = app.bridge.lock();
            bridge.tabs.remove_right(&opener_page);
            bridge.windows.remove_right(&home);
        }

        popup_asks_to_share(&app, &engine, popup, 6);
        assert!(app.display_request_for(&tab).is_none());
        assert_eq!(
            answers_to(&engine, popup),
            vec![json!({ "id": 6, "sourceId": null, "audio": false })]
        );
    }

    #[test]
    fn a_popup_windows_share_request_does_not_take_over_a_picker_its_window_already_shows() {
        let (app, engine, tab) = share_test_app();
        let popup = huddle_popup(&app, &engine, &tab);
        send_display_request(&app, &tab, 1);

        popup_asks_to_share(&app, &engine, popup, 7);
        assert_eq!(
            app.display_request_for(&tab).map(|request| request.origin),
            Some("https://meet.example".into())
        );
        assert_eq!(
            answers_to(&engine, popup),
            vec![json!({ "id": 7, "sourceId": null, "audio": false })]
        );
    }

    #[test]
    fn a_popup_windows_hello_gets_the_picker_config_in_the_popup() {
        let (app, engine, tab) = share_test_app();
        let popup = huddle_popup(&app, &engine, &tab);
        engine.emit(EngineEvent::PageMessage {
            tab: popup,
            message: PageMessage {
                kind: "displayMediaHello".into(),
                json: "{}".into(),
                frame_id: "popup-frame".into(),
                origin: Some("https://huddle.example".into()),
                main_frame: true,
            },
        });
        pump_share(&app);
        assert!(engine.calls().into_iter().any(|call| matches!(
            call,
            ardia_engine::mock::MockCall::Tab(tab, TabCommand::CallFrame { frame, kind, .. })
                if tab == popup && frame == "popup-frame" && kind == "config"
        )));
    }
}
