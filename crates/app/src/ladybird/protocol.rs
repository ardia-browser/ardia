pub const HUB_SERVER_MAGIC: u32 = 0x2518_ccc4;
pub const HUB_CLIENT_MAGIC: u32 = 0x6578_21bc;

pub mod server_msg {
    pub const INITIALIZE: i32 = 1;
    pub const INITIALIZE_RESPONSE: i32 = 2;
    pub const CREATE_VIEW: i32 = 3;
    pub const CREATE_VIEW_RESPONSE: i32 = 4;
    pub const UI_DID_START: i32 = 7;
    pub const VIEW_TRAVERSE_HISTORY_BY_DELTA: i32 = 67;
    pub const DESTROY_VIEW: i32 = 161;
    pub const VIEW_SET_VIEWPORT: i32 = 162;
    pub const VIEW_SET_PAGE_BACKGROUND_TO_SYSTEM_CANVAS: i32 = 165;
    pub const VIEW_ENQUEUE_KEY_EVENT: i32 = 167;
    pub const VIEW_ENQUEUE_MOUSE_EVENT: i32 = 168;
    pub const VIEW_ENQUEUE_PINCH_EVENT: i32 = 170;
    pub const VIEW_LOAD: i32 = 171;
    pub const VIEW_LOAD_HTML: i32 = 172;
    pub const VIEW_FIND_IN_PAGE: i32 = 173;
    pub const VIEW_SET_SYSTEM_VISIBILITY_STATE: i32 = 176;
    pub const VIEW_SET_HOSTS_REMOTE_LAYER: i32 = 180;
    pub const VIEW_SET_WANTS_FRAME_NOTIFICATIONS: i32 = 181;
    pub const VIEW_TAKE_FRAME_SNAPSHOT: i32 = 182;
    pub const VIEW_SET_HAS_SYSTEM_FOCUS: i32 = 186;
    pub const VIEW_RELOAD: i32 = 190;
    pub const VIEW_STOP_LOADING: i32 = 191;
    pub const VIEW_ZOOM_IN: i32 = 201;
    pub const VIEW_ZOOM_OUT: i32 = 202;
    pub const VIEW_RESET_ZOOM: i32 = 203;
    pub const VIEW_FIND_IN_PAGE_NEXT_MATCH: i32 = 208;
    pub const VIEW_FIND_IN_PAGE_PREVIOUS_MATCH: i32 = 209;
    pub const VIEW_FIND_IN_PAGE_END: i32 = 210;
    pub const VIEW_TOGGLE_PAGE_MUTE_STATE: i32 = 227;
}

pub mod client_msg {
    pub const APP_OPEN_URL_IN_NEW_TAB: i32 = 58;
    pub const APP_OPEN_URLS_IN_NEW_TABS: i32 = 70;
    pub const VIEW_FAVICON_CHANGE: i32 = 93;
    pub const VIEW_OPEN_NEW_VIEW: i32 = 105;
    pub const VIEW_NAVIGATION_LOAD_START: i32 = 107;
    pub const VIEW_NAVIGATION_LOAD_FINISH: i32 = 108;
    pub const VIEW_SET_REMOTE_LAYER: i32 = 117;
    pub const VIEW_DID_PRESENT_FRAME_IN_REMOTE_LAYER: i32 = 118;
    pub const VIEW_DID_TAKE_FRAME_SNAPSHOT: i32 = 119;
    pub const VIEW_STATE_CHANGED: i32 = 126;
    pub const VIEW_LOAD_START: i32 = 127;
    pub const VIEW_LOAD_FINISH: i32 = 128;
    pub const VIEW_CLOSE: i32 = 131;
    pub const VIEW_LINK_HOVER: i32 = 133;
    pub const VIEW_LINK_UNHOVER: i32 = 134;
    pub const VIEW_TITLE_CHANGE: i32 = 135;
    pub const VIEW_URL_CHANGE: i32 = 136;
    pub const VIEW_LOADING_STATE_CHANGE: i32 = 137;
    pub const VIEW_TOP_LEVEL_NAVIGATION_COMMIT: i32 = 138;
    pub const VIEW_FIND_IN_PAGE: i32 = 175;
    pub const VIEW_PAGE_BACKGROUND_COLOR_CHANGE: i32 = 176;
    pub const VIEW_WEB_CONTENT_CRASHED: i32 = 178;
}

pub const REMOTE_LAYER_KIND_CORE_ANIMATION_CONTEXT: u8 = 1;

#[derive(Default)]
pub struct Encoder {
    bytes: Vec<u8>,
}

impl Encoder {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn message(magic: u32, message_id: i32) -> Self {
        let mut encoder = Self::new();
        encoder.put_u32(magic);
        encoder.put_i32(message_id);
        encoder
    }

    pub fn put_bool(&mut self, value: bool) {
        self.bytes.push(u8::from(value));
    }

    pub fn put_u8(&mut self, value: u8) {
        self.bytes.push(value);
    }

    pub fn put_i32(&mut self, value: i32) {
        self.bytes.extend_from_slice(&value.to_ne_bytes());
    }

    pub fn put_u32(&mut self, value: u32) {
        self.bytes.extend_from_slice(&value.to_ne_bytes());
    }

    pub fn put_u64(&mut self, value: u64) {
        self.bytes.extend_from_slice(&value.to_ne_bytes());
    }

    pub fn put_f32(&mut self, value: f32) {
        self.bytes.extend_from_slice(&value.to_ne_bytes());
    }

    pub fn put_f64(&mut self, value: f64) {
        self.bytes.extend_from_slice(&value.to_bits().to_ne_bytes());
    }

    pub fn put_str(&mut self, value: &str) {
        self.put_u32(value.len() as u32);
        self.bytes.extend_from_slice(value.as_bytes());
    }

    pub fn put_utf16_string(&mut self, value: &str) {
        if value.is_ascii() {
            self.put_bool(true);
            self.put_u32(value.len() as u32);
            self.bytes.extend_from_slice(value.as_bytes());
        } else {
            let units: Vec<u16> = value.encode_utf16().collect();
            self.put_bool(false);
            self.put_u32(units.len() as u32);
            for unit in units {
                self.bytes.extend_from_slice(&unit.to_ne_bytes());
            }
        }
    }

    pub fn put_url(&mut self, url: &str) {
        self.put_str(url);
        self.put_bool(false);
    }

    pub fn put_empty_anonymous_buffer(&mut self) {
        self.put_bool(false);
    }

    pub fn finish(self) -> Vec<u8> {
        self.bytes
    }
}

pub struct Decoder<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Decoder<'a> {
    pub fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, pos: 0 }
    }

    fn take(&mut self, len: usize) -> Option<&'a [u8]> {
        let end = self.pos.checked_add(len)?;
        let slice = self.bytes.get(self.pos..end)?;
        self.pos = end;
        Some(slice)
    }

    pub fn get_bool(&mut self) -> Option<bool> {
        match self.get_u8()? {
            0 => Some(false),
            1 => Some(true),
            _ => None,
        }
    }

    pub fn get_u8(&mut self) -> Option<u8> {
        Some(self.take(1)?[0])
    }

    pub fn get_i32(&mut self) -> Option<i32> {
        Some(i32::from_ne_bytes(self.take(4)?.try_into().ok()?))
    }

    pub fn get_u32(&mut self) -> Option<u32> {
        Some(u32::from_ne_bytes(self.take(4)?.try_into().ok()?))
    }

    pub fn get_u64(&mut self) -> Option<u64> {
        Some(u64::from_ne_bytes(self.take(8)?.try_into().ok()?))
    }

    pub fn get_f64(&mut self) -> Option<f64> {
        Some(f64::from_bits(self.get_u64()?))
    }

    pub fn get_string(&mut self) -> Option<String> {
        let len = self.get_u32()? as usize;
        let bytes = self.take(len)?;
        Some(String::from_utf8_lossy(bytes).into_owned())
    }

    pub fn get_utf16_string(&mut self) -> Option<String> {
        let latin1 = self.get_bool()?;
        let len = self.get_u32()? as usize;
        if latin1 {
            let bytes = self.take(len)?;
            Some(bytes.iter().map(|&b| char::from(b)).collect())
        } else {
            let byte_len = len.checked_mul(2)?;
            let bytes = self.take(byte_len)?;
            let units: Vec<u16> = bytes
                .as_chunks::<2>()
                .0
                .iter()
                .copied()
                .map(u16::from_ne_bytes)
                .collect();
            Some(String::from_utf16_lossy(&units))
        }
    }

    pub fn get_url(&mut self) -> Option<String> {
        let serialized = self.get_string()?;
        let has_blob = self.get_bool()?;
        if has_blob {
            self.skip_blob_url_entry()?;
        }
        Some(serialized)
    }

    fn skip_blob_url_entry(&mut self) -> Option<()> {
        let has_blob = self.get_bool()?;
        if has_blob {
            let _ = self.get_string()?;
        }
        self.skip_origin()
    }

    fn skip_origin(&mut self) -> Option<()> {
        let opaque = self.get_bool()?;
        if opaque {
            let _ = self.take(16)?;
            let _ = self.get_u8()?;
            Some(())
        } else {
            let _ = self.get_string()?;
            let host_variant = self.get_u8()?;
            match host_variant {
                0 => {}
                1 => {
                    let _ = self.get_u32()?;
                }
                2 => {
                    let _ = self.take(16)?;
                }
                3 | 4 => {
                    let _ = self.get_string()?;
                }
                _ => return None,
            }
            if self.get_bool()? {
                let _ = self.take(2)?;
            }
            if self.get_bool()? {
                let _ = self.get_string()?;
            }
            Some(())
        }
    }
}

pub fn encode_hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

pub fn encode_default_ui_info_hex(dark: bool) -> String {
    let mut enc = Encoder::new();
    enc.put_bool(false);
    enc.put_bool(false);
    enc.put_i32(if dark { 1 } else { 2 });
    enc.put_bool(false);
    enc.put_bool(false);
    enc.put_bool(false);
    enc.put_bool(false);
    enc.put_bool(false);
    enc.put_bool(false);
    enc.put_bool(false);
    enc.put_bool(false);
    enc.put_bool(false);
    enc.put_bool(false);
    enc.put_bool(true);
    enc.put_bool(true);
    enc.put_bool(true);
    enc.put_bool(false);
    enc.put_bool(true);
    enc.put_bool(true);
    enc.put_bool(false);
    enc.put_bool(false);
    enc.put_bool(false);
    enc.put_bool(false);
    enc.put_u32(1);
    enc.put_str("en-US");
    enc.put_bool(false);
    enc.put_u32(0);
    encode_hex(&enc.finish())
}

pub fn encode_initialize() -> Vec<u8> {
    Encoder::message(HUB_SERVER_MAGIC, server_msg::INITIALIZE).finish()
}

pub fn encode_ui_did_start() -> Vec<u8> {
    Encoder::message(HUB_SERVER_MAGIC, server_msg::UI_DID_START).finish()
}

pub fn encode_create_view(private: bool, dpr: f64, prefer_dark: bool) -> Vec<u8> {
    let mut enc = Encoder::message(HUB_SERVER_MAGIC, server_msg::CREATE_VIEW);
    enc.put_u8(u8::from(private));
    enc.put_f64(dpr);
    enc.put_f64(60.0);
    enc.put_bool(false);
    enc.put_bool(false);
    enc.put_empty_anonymous_buffer();
    enc.put_bool(false);
    enc.put_bool(false);
    enc.put_bool(prefer_dark);
    enc.put_bool(true);
    enc.finish()
}

pub fn encode_destroy_view(view_id: u64) -> Vec<u8> {
    let mut enc = Encoder::message(HUB_SERVER_MAGIC, server_msg::DESTROY_VIEW);
    enc.put_u64(view_id);
    enc.finish()
}

pub fn encode_view_set_viewport(view_id: u64, width: i32, height: i32, dpr: f64) -> Vec<u8> {
    let mut enc = Encoder::message(HUB_SERVER_MAGIC, server_msg::VIEW_SET_VIEWPORT);
    enc.put_u64(view_id);
    enc.put_i32(width.max(1));
    enc.put_i32(height.max(1));
    enc.put_f64(dpr);
    enc.finish()
}

pub fn encode_view_set_hosts_remote_layer(view_id: u64, hosts: bool) -> Vec<u8> {
    let mut enc = Encoder::message(HUB_SERVER_MAGIC, server_msg::VIEW_SET_HOSTS_REMOTE_LAYER);
    enc.put_u64(view_id);
    enc.put_bool(hosts);
    enc.finish()
}

pub fn encode_view_set_wants_frame_notifications(view_id: u64, wants: bool) -> Vec<u8> {
    let mut enc = Encoder::message(
        HUB_SERVER_MAGIC,
        server_msg::VIEW_SET_WANTS_FRAME_NOTIFICATIONS,
    );
    enc.put_u64(view_id);
    enc.put_bool(wants);
    enc.finish()
}

pub fn encode_view_set_visibility(view_id: u64, visible: bool) -> Vec<u8> {
    let mut enc = Encoder::message(
        HUB_SERVER_MAGIC,
        server_msg::VIEW_SET_SYSTEM_VISIBILITY_STATE,
    );
    enc.put_u64(view_id);
    enc.put_u8(if visible { 0 } else { 1 });
    enc.finish()
}

pub fn encode_view_set_focus(view_id: u64, focused: bool) -> Vec<u8> {
    let mut enc = Encoder::message(HUB_SERVER_MAGIC, server_msg::VIEW_SET_HAS_SYSTEM_FOCUS);
    enc.put_u64(view_id);
    enc.put_bool(focused);
    enc.finish()
}

pub fn encode_view_set_dark_canvas(view_id: u64, dark: bool) -> Vec<u8> {
    let mut enc = Encoder::message(
        HUB_SERVER_MAGIC,
        server_msg::VIEW_SET_PAGE_BACKGROUND_TO_SYSTEM_CANVAS,
    );
    enc.put_u64(view_id);
    enc.put_bool(dark);
    enc.finish()
}

pub fn encode_view_load(view_id: u64, url: &str) -> Vec<u8> {
    let mut enc = Encoder::message(HUB_SERVER_MAGIC, server_msg::VIEW_LOAD);
    enc.put_u64(view_id);
    enc.put_url(url);
    enc.put_u8(0);
    enc.finish()
}

pub fn encode_view_load_html(view_id: u64, html: &str) -> Vec<u8> {
    let mut enc = Encoder::message(HUB_SERVER_MAGIC, server_msg::VIEW_LOAD_HTML);
    enc.put_u64(view_id);
    enc.put_str(html);
    enc.finish()
}

pub fn encode_view_reload(view_id: u64, bypass_cache: bool) -> Vec<u8> {
    let mut enc = Encoder::message(HUB_SERVER_MAGIC, server_msg::VIEW_RELOAD);
    enc.put_u64(view_id);
    enc.put_u8(u8::from(bypass_cache));
    enc.finish()
}

pub fn encode_view_stop_loading(view_id: u64) -> Vec<u8> {
    let mut enc = Encoder::message(HUB_SERVER_MAGIC, server_msg::VIEW_STOP_LOADING);
    enc.put_u64(view_id);
    enc.finish()
}

pub fn encode_view_traverse_history_by_delta(view_id: u64, delta: i32) -> Vec<u8> {
    let mut enc = Encoder::message(HUB_SERVER_MAGIC, server_msg::VIEW_TRAVERSE_HISTORY_BY_DELTA);
    enc.put_u64(view_id);
    enc.put_i32(delta);
    enc.finish()
}

pub fn encode_view_zoom_step(view_id: u64, direction: i32) -> Vec<u8> {
    let msg_id = match direction.signum() {
        1 => server_msg::VIEW_ZOOM_IN,
        -1 => server_msg::VIEW_ZOOM_OUT,
        _ => server_msg::VIEW_RESET_ZOOM,
    };
    let mut enc = Encoder::message(HUB_SERVER_MAGIC, msg_id);
    enc.put_u64(view_id);
    enc.finish()
}

pub fn encode_view_toggle_mute(view_id: u64) -> Vec<u8> {
    let mut enc = Encoder::message(HUB_SERVER_MAGIC, server_msg::VIEW_TOGGLE_PAGE_MUTE_STATE);
    enc.put_u64(view_id);
    enc.finish()
}

pub fn encode_view_find_in_page(view_id: u64, query: &str) -> Vec<u8> {
    let mut enc = Encoder::message(HUB_SERVER_MAGIC, server_msg::VIEW_FIND_IN_PAGE);
    enc.put_u64(view_id);
    enc.put_utf16_string(query);
    enc.put_i32(0);
    enc.finish()
}

pub fn encode_view_find_next(view_id: u64, forward: bool) -> Vec<u8> {
    let msg_id = if forward {
        server_msg::VIEW_FIND_IN_PAGE_NEXT_MATCH
    } else {
        server_msg::VIEW_FIND_IN_PAGE_PREVIOUS_MATCH
    };
    let mut enc = Encoder::message(HUB_SERVER_MAGIC, msg_id);
    enc.put_u64(view_id);
    enc.finish()
}

pub fn encode_view_find_end(view_id: u64) -> Vec<u8> {
    let mut enc = Encoder::message(HUB_SERVER_MAGIC, server_msg::VIEW_FIND_IN_PAGE_END);
    enc.put_u64(view_id);
    enc.finish()
}

pub fn encode_view_take_frame_snapshot(view_id: u64, request_id: u64) -> Vec<u8> {
    let mut enc = Encoder::message(HUB_SERVER_MAGIC, server_msg::VIEW_TAKE_FRAME_SNAPSHOT);
    enc.put_u64(view_id);
    enc.put_u64(request_id);
    enc.finish()
}

#[derive(Clone, Copy, Debug)]
pub struct MouseEventPayload {
    pub kind: u8,
    pub x: i32,
    pub y: i32,
    pub screen_x: i32,
    pub screen_y: i32,
    pub button: u8,
    pub buttons: u8,
    pub modifiers: u32,
    pub wheel_delta_x: f64,
    pub wheel_delta_y: f64,
    pub wheel_tick_120ths_x: f64,
    pub wheel_tick_120ths_y: f64,
    pub wheel_precision: u8,
    pub scroll_phase: u8,
    pub click_count: i32,
}

pub fn encode_view_mouse_event(view_id: u64, input_id: u64, event: MouseEventPayload) -> Vec<u8> {
    let mut enc = Encoder::message(HUB_SERVER_MAGIC, server_msg::VIEW_ENQUEUE_MOUSE_EVENT);
    enc.put_u64(view_id);
    enc.put_u64(input_id);
    enc.put_u8(event.kind);
    enc.put_i32(event.x);
    enc.put_i32(event.y);
    enc.put_i32(event.screen_x);
    enc.put_i32(event.screen_y);
    enc.put_u8(event.button);
    enc.put_u8(event.buttons);
    enc.put_u32(event.modifiers);
    enc.put_f64(event.wheel_delta_x);
    enc.put_f64(event.wheel_delta_y);
    enc.put_f64(event.wheel_tick_120ths_x);
    enc.put_f64(event.wheel_tick_120ths_y);
    enc.put_u8(event.wheel_precision);
    enc.put_u8(event.scroll_phase);
    enc.put_i32(event.click_count);
    enc.put_bool(false);
    enc.put_u64(input_id);
    enc.put_bool(false);
    enc.put_bool(false);
    enc.put_bool(false);
    enc.put_bool(false);
    enc.finish()
}

#[derive(Clone, Copy, Debug)]
pub struct KeyEventPayload {
    pub kind: u8,
    pub key: u8,
    pub modifiers: u32,
    pub code_point: u32,
    pub repeat: bool,
    pub should_insert_text: bool,
}

pub fn encode_view_key_event(view_id: u64, input_id: u64, event: KeyEventPayload) -> Vec<u8> {
    let mut enc = Encoder::message(HUB_SERVER_MAGIC, server_msg::VIEW_ENQUEUE_KEY_EVENT);
    enc.put_u64(view_id);
    enc.put_u64(input_id);
    enc.put_u8(event.kind);
    enc.put_u8(event.key);
    enc.put_u32(event.modifiers);
    enc.put_u32(event.code_point);
    enc.put_bool(event.repeat);
    enc.put_bool(event.should_insert_text);
    enc.put_bool(false);
    enc.put_bool(false);
    enc.put_u64(input_id);
    enc.put_u32(0);
    enc.put_bool(false);
    enc.put_u8(event.key);
    enc.put_u8(event.key);
    enc.finish()
}

pub fn encode_view_pinch_event(
    view_id: u64,
    x: i32,
    y: i32,
    modifiers: u32,
    scale_delta: f64,
    continues: bool,
    input_id: u64,
) -> Vec<u8> {
    let mut enc = Encoder::message(HUB_SERVER_MAGIC, server_msg::VIEW_ENQUEUE_PINCH_EVENT);
    enc.put_u64(view_id);
    enc.put_i32(x);
    enc.put_i32(y);
    enc.put_u32(modifiers);
    enc.put_f64(scale_delta);
    enc.put_bool(false);
    enc.put_bool(false);
    enc.put_bool(continues);
    enc.put_u64(input_id);
    enc.finish()
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct DecodedViewState {
    pub url: String,
    pub displayed_url: String,
    pub title: String,
    pub is_loading: bool,
    pub crash_overlay_active: bool,
    pub zoom_level: f64,
    pub can_navigate_back: bool,
    pub can_navigate_forward: bool,
}

pub fn decode_view_state_prefix(dec: &mut Decoder<'_>) -> Option<DecodedViewState> {
    let url = dec.get_url()?;
    let displayed_url = dec.get_url()?;
    let title = dec.get_utf16_string()?;
    let _handle = dec.get_string()?;
    let is_loading = dec.get_bool()?;
    let crash_overlay_active = dec.get_bool()?;
    let _crash_url = dec.get_string()?;
    let _crash_mem = dec.get_bool()?;
    if dec.get_bool()? {
        let _ = dec.get_string()?;
    }
    if dec.get_bool()? {
        let _ = dec.get_string()?;
    }
    let zoom_level = dec.get_f64()?;
    let _host = dec.get_string()?;
    let _pid = dec.get_i32()?;
    let _can_report = dec.get_bool()?;
    let _can_undo = dec.get_bool()?;
    let _can_redo = dec.get_bool()?;
    let _can_view_source = dec.get_bool()?;
    let can_navigate_back = dec.get_bool()?;
    let can_navigate_forward = dec.get_bool()?;
    Some(DecodedViewState {
        url,
        displayed_url,
        title,
        is_loading,
        crash_overlay_active,
        zoom_level,
        can_navigate_back,
        can_navigate_forward,
    })
}

#[derive(Clone, Debug, PartialEq)]
pub enum DecodedHubMessage {
    InitializeResponse,
    CreateViewResponse {
        view_id: u64,
        state: DecodedViewState,
    },
    ViewSetRemoteLayer {
        view_id: u64,
        kind: u8,
        context_id: u64,
    },
    ViewDidPresentFrameInRemoteLayer {
        view_id: u64,
        width: i32,
        height: i32,
        dpr: f64,
    },
    ViewDidTakeFrameSnapshot {
        view_id: u64,
        request_id: u64,
        has_bitmap: bool,
    },
    ViewStateChanged {
        view_id: u64,
        state: DecodedViewState,
    },
    ViewTitleChange {
        view_id: u64,
        title: String,
    },
    ViewUrlChange {
        view_id: u64,
        url: String,
    },
    ViewLoadingStateChange {
        view_id: u64,
        loading: bool,
    },
    ViewLoadStart {
        view_id: u64,
    },
    ViewLoadFinish {
        view_id: u64,
        url: String,
    },
    ViewNavigationLoadStart {
        view_id: u64,
        url: String,
    },
    ViewNavigationLoadFinish {
        view_id: u64,
        url: String,
    },
    ViewTopLevelNavigationCommit {
        view_id: u64,
    },
    ViewClose {
        view_id: u64,
    },
    ViewFindInPage {
        view_id: u64,
        current_match_index: u64,
        total_match_count: Option<u64>,
    },
    ViewWebContentCrashed {
        view_id: u64,
    },
    AppOpenUrlInNewTab {
        url: String,
        activate: bool,
        source_view_id: Option<u64>,
    },
    Ignored {
        magic: u32,
        message_id: i32,
    },
}

pub fn decode_hub_message(bytes: &[u8]) -> Option<DecodedHubMessage> {
    let mut dec = Decoder::new(bytes);
    let magic = dec.get_u32()?;
    let message_id = dec.get_i32()?;

    if magic == HUB_SERVER_MAGIC {
        return match message_id {
            server_msg::INITIALIZE_RESPONSE => Some(DecodedHubMessage::InitializeResponse),
            server_msg::CREATE_VIEW_RESPONSE => {
                let view_id = dec.get_u64()?;
                let state = decode_view_state_prefix(&mut dec)?;
                Some(DecodedHubMessage::CreateViewResponse { view_id, state })
            }
            _ => Some(DecodedHubMessage::Ignored { magic, message_id }),
        };
    }

    if magic != HUB_CLIENT_MAGIC {
        return Some(DecodedHubMessage::Ignored { magic, message_id });
    }

    match message_id {
        client_msg::VIEW_SET_REMOTE_LAYER => {
            let view_id = dec.get_u64()?;
            let kind = dec.get_u8()?;
            let context_id = dec.get_u64()?;
            Some(DecodedHubMessage::ViewSetRemoteLayer {
                view_id,
                kind,
                context_id,
            })
        }
        client_msg::VIEW_DID_PRESENT_FRAME_IN_REMOTE_LAYER => {
            let view_id = dec.get_u64()?;
            let width = dec.get_i32()?;
            let height = dec.get_i32()?;
            let dpr = dec.get_f64()?;
            Some(DecodedHubMessage::ViewDidPresentFrameInRemoteLayer {
                view_id,
                width,
                height,
                dpr,
            })
        }
        client_msg::VIEW_DID_TAKE_FRAME_SNAPSHOT => {
            let view_id = dec.get_u64()?;
            let request_id = dec.get_u64()?;
            let has_bitmap = dec.get_bool()?;
            Some(DecodedHubMessage::ViewDidTakeFrameSnapshot {
                view_id,
                request_id,
                has_bitmap,
            })
        }
        client_msg::VIEW_STATE_CHANGED => {
            let view_id = dec.get_u64()?;
            let state = decode_view_state_prefix(&mut dec)?;
            Some(DecodedHubMessage::ViewStateChanged { view_id, state })
        }
        client_msg::VIEW_TITLE_CHANGE => {
            let view_id = dec.get_u64()?;
            let title = dec.get_utf16_string()?;
            Some(DecodedHubMessage::ViewTitleChange { view_id, title })
        }
        client_msg::VIEW_URL_CHANGE => {
            let view_id = dec.get_u64()?;
            let url = dec.get_url()?;
            Some(DecodedHubMessage::ViewUrlChange { view_id, url })
        }
        client_msg::VIEW_LOADING_STATE_CHANGE => {
            let view_id = dec.get_u64()?;
            let loading = dec.get_bool()?;
            Some(DecodedHubMessage::ViewLoadingStateChange { view_id, loading })
        }
        client_msg::VIEW_LOAD_START => {
            let view_id = dec.get_u64()?;
            Some(DecodedHubMessage::ViewLoadStart { view_id })
        }
        client_msg::VIEW_LOAD_FINISH => {
            let view_id = dec.get_u64()?;
            let url = dec.get_url()?;
            Some(DecodedHubMessage::ViewLoadFinish { view_id, url })
        }
        client_msg::VIEW_NAVIGATION_LOAD_START => {
            let view_id = dec.get_u64()?;
            let url = dec.get_url()?;
            Some(DecodedHubMessage::ViewNavigationLoadStart { view_id, url })
        }
        client_msg::VIEW_NAVIGATION_LOAD_FINISH => {
            let view_id = dec.get_u64()?;
            let url = dec.get_url()?;
            Some(DecodedHubMessage::ViewNavigationLoadFinish { view_id, url })
        }
        client_msg::VIEW_TOP_LEVEL_NAVIGATION_COMMIT => {
            let view_id = dec.get_u64()?;
            Some(DecodedHubMessage::ViewTopLevelNavigationCommit { view_id })
        }
        client_msg::VIEW_CLOSE => {
            let view_id = dec.get_u64()?;
            Some(DecodedHubMessage::ViewClose { view_id })
        }
        client_msg::VIEW_FIND_IN_PAGE => {
            let view_id = dec.get_u64()?;
            let current_match_index = dec.get_u64()?;
            let total_match_count = if dec.get_bool()? {
                Some(dec.get_u64()?)
            } else {
                None
            };
            Some(DecodedHubMessage::ViewFindInPage {
                view_id,
                current_match_index,
                total_match_count,
            })
        }
        client_msg::VIEW_WEB_CONTENT_CRASHED => {
            let view_id = dec.get_u64()?;
            Some(DecodedHubMessage::ViewWebContentCrashed { view_id })
        }
        client_msg::APP_OPEN_URL_IN_NEW_TAB => {
            let url = dec.get_url()?;
            let activate = dec.get_i32()? == 0;
            let source_view_id = if dec.get_bool()? {
                Some(dec.get_u64()?)
            } else {
                None
            };
            Some(DecodedHubMessage::AppOpenUrlInNewTab {
                url,
                activate,
                source_view_id,
            })
        }
        _ => Some(DecodedHubMessage::Ignored { magic, message_id }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_and_decodes_remote_layer_message() {
        let mut enc = Encoder::message(HUB_CLIENT_MAGIC, client_msg::VIEW_SET_REMOTE_LAYER);
        enc.put_u64(42);
        enc.put_u8(REMOTE_LAYER_KIND_CORE_ANIMATION_CONTEXT);
        enc.put_u64(0x1234_5678);
        let decoded = decode_hub_message(&enc.finish()).unwrap();
        assert_eq!(
            decoded,
            DecodedHubMessage::ViewSetRemoteLayer {
                view_id: 42,
                kind: REMOTE_LAYER_KIND_CORE_ANIMATION_CONTEXT,
                context_id: 0x1234_5678,
            }
        );
    }

    #[test]
    fn encodes_and_decodes_utf16_and_url() {
        let mut enc = Encoder::message(HUB_CLIENT_MAGIC, client_msg::VIEW_TITLE_CHANGE);
        enc.put_u64(7);
        enc.put_utf16_string("Ladybird — LibWeb 🐞");
        let decoded = decode_hub_message(&enc.finish()).unwrap();
        assert_eq!(
            decoded,
            DecodedHubMessage::ViewTitleChange {
                view_id: 7,
                title: "Ladybird — LibWeb 🐞".to_owned(),
            }
        );

        let mut enc = Encoder::message(HUB_CLIENT_MAGIC, client_msg::VIEW_URL_CHANGE);
        enc.put_u64(7);
        enc.put_url("https://ladybird.org/");
        let decoded = decode_hub_message(&enc.finish()).unwrap();
        assert_eq!(
            decoded,
            DecodedHubMessage::ViewUrlChange {
                view_id: 7,
                url: "https://ladybird.org/".to_owned(),
            }
        );
    }
}
