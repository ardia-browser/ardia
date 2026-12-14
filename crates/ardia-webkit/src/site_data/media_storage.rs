use ardia_state::model::PageEngine;
use serde_json::Value;

use super::unique_json::{ParsedJson, parse_unique_json};

pub const MAX_KEY_BYTES: usize = 128;
pub const MAX_JSON_BYTES: usize = 64 * 1024;
pub const MAX_JSON_DEPTH: usize = 8;
pub const MAX_JSON_NODES: usize = 256;
pub const MAX_PLAIN_BYTES: usize = 128;

const SIG_WIDEVINE: u32 = 1 << 0;
const SIG_PLAYREADY: u32 = 1 << 1;
const SIG_FAIRPLAY: u32 = 1 << 2;
const SIG_CLEARKEY: u32 = 1 << 3;
const SIG_PRIMETIME: u32 = 1 << 4;
const SIG_VENDORS: u32 = SIG_WIDEVINE | SIG_PLAYREADY | SIG_FAIRPLAY | SIG_CLEARKEY | SIG_PRIMETIME;
const SIG_DRM_KEY: u32 = 1 << 5;
const SIG_CAP_KEY: u32 = 1 << 6;
const SIG_CODEC_KEY: u32 = 1 << 7;
const SIG_DRM_CAP_KEY: u32 = 1 << 8;
const SIG_MEDIA_DATA: u32 = 1 << 9;
const SIG_CODEC_VAL: u32 = 1 << 10;
const SIG_CENC: u32 = 1 << 11;
const SIG_CBCS: u32 = 1 << 12;
const SIG_SAW_NEG: u32 = 1 << 13;
const SIG_VETO: u32 = 1 << 14;

const F_POS: u32 = 1 << 0;
const F_NEG: u32 = 1 << 1;
const F_OBJ_REJ: u32 = 1 << 2;
const F_MEDIA: u32 = 1 << 3;

const AUTH_WORDS: &str = "account auth bearer cookie credential credentials csrf email entitlement entitlements jwt login member oauth pass password profile refresh secret session sid signin sso sub subscriber token uid user userid username xsrf";
const PREF_WORDS: &str = "autoplay bandwidth bitrate caption captions cc chapter cue dark download episode favorite history lang language layout locale mute muted playback position pref preference preferences preferred prefs progress quality rate recent region repeat resolution resume seek setting settings shuffle speed subtitle subtitles theater theme time timestamp track volume watched";
const META_WORDS: &str = "at cached cachedat created createdat expires expiresat expiry fetched fetchedat saved savedat ts ttl updated updatedat version";
const ALLOWED_NESTED_WORDS: &str = "active alpha apple at audio available cache cached cachedat can cap capabilities capability caps cbcs cdm cenc check clearkey client codec codecs color config configuration configurations container containers content contenttype created createdat crypto data decode decoding default detected disable disabled distinctive dolby dolbyvision drm dv eme enable enabled enc encrypted encryption expires expiresat expiry fairplay feature features fetched fetchedat format formats fps hardware has hdcp hdr hdr10 hevc hlg hw id identifier info init initdata initdatatype initdatatypes is key keysystem keysystems l1 l2 l3 level levels license list max media mime min mode modes native no not output package parameters persistent play player playready policy primetime probe probed protection ready required result results robustness saved savedat scheme schemes sdr sec secure security sessiontype sessiontypes sl150 sl2000 sl3000 software state status support supported supports sw system systems ts ttl type types uhd unsupported updated updatedat value values version video vision watch widevine";
const PLAYREADY_SYSTEMS: &str = "com.microsoft.playready com.microsoft.playready.recommendation com.microsoft.playready.recommendation.3000 com.microsoft.playready.hardware com.microsoft.playready.software";
const CODEC_WORDS: &str = "avc h264 h265 hevc vp8 vp9 av1 aac opus vorbis flac ac3 ac-3 ec3 ec-3 eac3 mp4a mp4v dvh1 dvhe";
const MEDIA_ENUM_WORDS: &str = "required optional not-allowed temporary persistent-license persistent-usage-record keyids webm mp4 hls dash plain sdr hdr hdr10 hlg dv dolbyvision uhd video audio drm eme cdm cbcs-1-9 cenc-1-0";
const POS_TOKENS: &str = "supported available yes true ok probably maybe native hardware software";
const NEG_TOKENS: &str = "unsupported unavailable no none false empty unknown";

#[derive(Clone, Copy, PartialEq, Eq)]
enum FieldKind {
    General,
    Drm,
    Hdcp,
    Meta,
}

#[derive(Clone, Copy)]
struct WalkCtx {
    kind: FieldKind,
    in_drm_or_cap: bool,
    in_codec: bool,
}

#[derive(Clone, Copy, Default)]
pub(super) struct MediaSignals {
    bits: u32,
    supported: u32,
    rejected: u32,
}

impl MediaSignals {
    pub(super) fn is_engine_media_storage(self) -> bool {
        (self.bits & SIG_VETO) == 0
            && (((self.bits & (SIG_DRM_KEY | SIG_CAP_KEY)) != 0
                && (self.bits & (SIG_MEDIA_DATA | SIG_CENC | SIG_CBCS)) != 0)
                || (self.bits & SIG_DRM_CAP_KEY) != 0
                || ((self.bits & SIG_CODEC_KEY) != 0 && (self.bits & SIG_CODEC_VAL) != 0))
    }

    pub(super) fn is_foreign_to(self, engine: PageEngine) -> bool {
        let live = |v: u32| (self.supported & v) != 0 && (self.rejected & v) == 0;
        let cenc_only = (self.bits & (SIG_SAW_NEG | SIG_CENC | SIG_CBCS)) == SIG_CENC;
        self.is_engine_media_storage()
            && match engine {
                PageEngine::Webkit => {
                    (live(SIG_WIDEVINE) || live(SIG_PLAYREADY) || cenc_only)
                        && (self.supported & SIG_FAIRPLAY) == 0
                }
                PageEngine::Chromium => {
                    live(SIG_FAIRPLAY) && (self.supported & (SIG_WIDEVINE | SIG_PLAYREADY)) == 0
                }
            }
    }
}

#[derive(Default)]
struct NodeOut {
    signals: u32,
    supported: u32,
    rejected: u32,
    flags: u32,
}

impl NodeOut {
    fn media(&mut self, extra: u32) {
        self.signals |= SIG_MEDIA_DATA | extra;
        self.flags |= F_MEDIA;
    }
    fn neg(&mut self) {
        self.flags |= F_NEG;
        self.signals |= SIG_SAW_NEG;
    }
    fn pos(&mut self, in_drm_or_cap: bool) {
        self.flags |= F_POS;
        self.signals |= u32::from(in_drm_or_cap) * SIG_MEDIA_DATA;
    }
    fn merge_child(&mut self, c: &Self) {
        self.supported |= c.supported;
        self.rejected |= c.rejected;
        self.flags |= c.flags & (F_POS | F_MEDIA);
    }
    fn is_rejected(&self) -> bool {
        (self.flags & F_OBJ_REJ) != 0
            || ((self.flags & F_NEG) != 0
                && (self.flags & (F_POS | F_MEDIA)) == 0
                && self.supported == 0)
    }
}

fn in_words(list: &str, word: &str) -> bool {
    list.split(' ').any(|w| w == word)
}

fn has_word(words: &[String], list: &str) -> bool {
    words.iter().any(|w| in_words(list, w))
}

fn split_words(input: &str) -> Vec<String> {
    let (mut out, mut cur, cs) = (Vec::new(), String::new(), input.as_bytes());
    for (i, &b) in cs.iter().enumerate() {
        if !b.is_ascii_alphanumeric() {
            if !cur.is_empty() {
                out.push(std::mem::take(&mut cur));
            }
            continue;
        }
        let split = !cur.is_empty()
            && b.is_ascii_uppercase()
            && (i > 0 && (cs[i - 1].is_ascii_lowercase() || cs[i - 1].is_ascii_digit())
                || cs.get(i + 1).is_some_and(u8::is_ascii_lowercase));
        if split {
            out.push(std::mem::take(&mut cur));
        }
        cur.push((b as char).to_ascii_lowercase());
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

fn key_system_vendor(raw: &str) -> Option<u32> {
    let s = raw.trim().to_ascii_lowercase();
    match s.as_str() {
        "com.widevine.alpha" => Some(SIG_WIDEVINE),
        "com.apple.fps" => Some(SIG_FAIRPLAY),
        "org.w3.clearkey" => Some(SIG_CLEARKEY),
        "com.adobe.primetime" => Some(SIG_PRIMETIME),
        _ if in_words(PLAYREADY_SYSTEMS, &s) => Some(SIG_PLAYREADY),
        _ if s.strip_prefix("com.apple.fps.").is_some_and(|r| {
            (1..=16).contains(&r.len())
                && r.bytes().any(|b| b.is_ascii_digit())
                && r.bytes()
                    .all(|b| b.is_ascii_digit() || matches!(b, b'.' | b'_'))
        }) =>
        {
            Some(SIG_FAIRPLAY)
        }
        _ => None,
    }
}

fn is_malformed_key_system(raw: &str) -> bool {
    let s = raw.trim().to_ascii_lowercase();
    key_system_vendor(&s).is_none()
        && "com.widevine. com.apple.fps. com.microsoft.playready. org.w3.clearkey. com.adobe.primetime."
            .split(' ')
            .any(|p| s.starts_with(p))
}

fn vendor_of_words(words: &[String]) -> Option<u32> {
    let mut mask = 0u32;
    for (i, w) in words.iter().enumerate() {
        match (w.as_str(), words.get(i + 1).map(String::as_str)) {
            ("widevine", _) | ("wide", Some("vine")) => mask |= SIG_WIDEVINE,
            ("fairplay", _) | ("fair", Some("play")) => mask |= SIG_FAIRPLAY,
            ("playready", _) | ("play", Some("ready")) => mask |= SIG_PLAYREADY,
            ("clearkey", _) | ("clear", Some("key")) => mask |= SIG_CLEARKEY,
            ("primetime", _) | ("prime", Some("time")) => mask |= SIG_PRIMETIME,
            _ => {}
        }
    }
    (mask.count_ones() == 1).then_some(mask)
}

fn is_drm_words(words: &[String]) -> bool {
    has_word(words, "drm eme cdm encryption hdcp keysystem keysystems")
        || vendor_of_words(words).is_some()
        || words.windows(2).any(|p| {
            matches!(
                (p[0].as_str(), p[1].as_str()),
                ("security", "level" | "levels")
                    | ("key", "system" | "systems")
                    | ("init", "data")
                    | ("session", "type" | "types")
            )
        })
}

fn is_eme_session_types(words: &[String]) -> bool {
    words.len() == 2 && words[0] == "session" && matches!(words[1].as_str(), "type" | "types")
}

fn key_context(ks: Option<u32>, words: &[String], parent: FieldKind) -> (u32, FieldKind) {
    let drm = ks.is_some() || is_drm_words(words);
    let bits = (u32::from(drm) * SIG_DRM_KEY)
        | (u32::from(has_word(words, "capability capabilities caps codec codecs")) * SIG_CAP_KEY)
        | (u32::from(has_word(words, "codec codecs contenttype")) * SIG_CODEC_KEY);
    let kind = if !words.is_empty() && words.iter().all(|w| in_words(META_WORDS, w)) {
        FieldKind::Meta
    } else if has_word(words, "hdcp") {
        FieldKind::Hdcp
    } else if drm {
        FieldKind::Drm
    } else {
        parent
    };
    (bits, kind)
}

fn support_polarity(words: &[String]) -> Option<bool> {
    let r: Vec<&str> = words.iter().map(String::as_str).collect();
    match r.as_slice() {
        ["supported" | "support" | "available" | "enabled" | "detected" | "status" | "result"]
        | ["is", "supported" | "available" | "enabled" | "detected"]
        | ["can", "play"] => Some(true),
        ["disabled" | "unsupported"]
        | ["is", "disabled" | "unsupported"]
        | ["not", "supported" | "available" | "enabled" | "detected"] => Some(false),
        _ => None,
    }
}

pub(super) fn is_allowed_nested_key(words: &[String]) -> bool {
    !words.is_empty()
        && !has_word(words, AUTH_WORDS)
        && !has_word(words, PREF_WORDS)
        && words.iter().all(|w| {
            in_words(ALLOWED_NESTED_WORDS, w)
                || is_codec_token(w)
                || w.bytes().all(|b| b.is_ascii_digit())
        })
}

fn is_hdcp_token(raw: &str) -> bool {
    let lower = raw.trim().to_ascii_lowercase();
    let s = lower
        .strip_prefix("hdcp")
        .unwrap_or(&lower)
        .trim_start_matches(['-', '_', ' ', 'v'])
        .as_bytes();
    s.len() == 3
        && matches!(s[0], b'1' | b'2')
        && matches!(s[1], b'.' | b'_')
        && s[2].is_ascii_digit()
}

fn is_codec_token(token: &str) -> bool {
    in_words(CODEC_WORDS, token)
        || "avc1. avc3. hvc1. hev1. vp09. av01. mp4a. dvh1. dvhe."
            .split(' ')
            .find_map(|p| token.strip_prefix(p))
            .is_some_and(|rest| {
                !rest.is_empty()
                    && rest.split('.').all(|s| {
                        (1..=8).contains(&s.len())
                            && s.bytes()
                                .all(|b| b.is_ascii_hexdigit() || b"lhm".contains(&b))
                    })
            })
}

fn is_mime_content_type(raw: &str) -> bool {
    let mut parts = raw.trim().split(';');
    let mime = parts.next().unwrap_or("").trim().to_ascii_lowercase();
    if raw.trim().len() > MAX_PLAIN_BYTES
        || !in_words(
            "video/mp4 audio/mp4 video/webm audio/webm video/mp2t application/vnd.apple.mpegurl application/dash+xml",
            &mime,
        )
    {
        return false;
    }
    parts.map(str::trim).filter(|p| !p.is_empty()).all(|p| {
        let Some((k, v)) = p.split_once('=') else {
            return false;
        };
        let (key, raw_val) = (k.trim().to_ascii_lowercase(), v.trim());
        let val = if raw_val.starts_with(['"', '\'']) || raw_val.ends_with(['"', '\'']) {
            let b = raw_val.as_bytes();
            if b.len() < 2 || b[0] != b[b.len() - 1] {
                return false;
            }
            &raw_val[1..raw_val.len() - 1]
        } else {
            raw_val
        };
        if key == "codecs" {
            let cs: Vec<_> = val
                .split(',')
                .map(str::trim)
                .filter(|c| !c.is_empty())
                .collect();
            (1..=8).contains(&cs.len())
                && cs.iter().all(|c| is_codec_token(&c.to_ascii_lowercase()))
        } else {
            matches!(key.as_str(), "profiles" | "cryptoblockformat")
                && (1..=32).contains(&val.len())
                && !val.chars().any(char::is_whitespace)
        }
    })
}

fn token_vendor(lower: &str) -> Option<(u32, u32)> {
    match lower {
        "widevine" => Some((SIG_WIDEVINE, 0)),
        "fairplay" => Some((SIG_FAIRPLAY, 0)),
        "playready" => Some((SIG_PLAYREADY, 0)),
        "clearkey" => Some((SIG_CLEARKEY, 0)),
        "primetime" => Some((SIG_PRIMETIME, 0)),
        "l1" | "l2" | "l3" | "hw_secure_all" | "hw_secure_decode" | "hw_secure_crypto"
        | "sw_secure_decode" | "sw_secure_crypto" => Some((SIG_WIDEVINE, SIG_DRM_CAP_KEY)),
        "sl150" | "sl2000" | "sl3000" => Some((SIG_PLAYREADY, SIG_DRM_CAP_KEY)),
        _ => None,
    }
}

fn inspect_string(text: &str, ctx: WalkCtx, out: &mut NodeOut) {
    let trimmed = text.trim();
    if trimmed.len() > MAX_PLAIN_BYTES {
        out.signals |= SIG_VETO;
        return;
    }
    if ctx.kind == FieldKind::Meta {
        let valid = (1..=32).contains(&trimmed.len())
            && trimmed.bytes().any(|b| b.is_ascii_digit())
            && trimmed
                .bytes()
                .all(|b| b.is_ascii_digit() || b".-:TZv".contains(&b));
        out.signals |= if valid { 0 } else { SIG_VETO };
        return;
    }
    if trimmed.is_empty() {
        return out.neg();
    }
    if is_mime_content_type(trimmed) {
        return out.media(SIG_CODEC_VAL);
    }
    let parts: Vec<_> = trimmed
        .split(',')
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .collect();
    if !(1..=8).contains(&parts.len()) || parts.iter().any(|p| p.chars().any(char::is_whitespace)) {
        out.signals |= SIG_VETO;
        return;
    }
    let (mut part_vendors, mut part_neg) = (0u32, false);
    let drm_cap = u32::from(ctx.in_drm_or_cap) * SIG_DRM_CAP_KEY;
    for part in parts {
        if let Some(v) = key_system_vendor(part) {
            part_vendors |= v;
            out.media(drm_cap);
            continue;
        }
        let lower = part.to_ascii_lowercase();
        if let Some((v, extra)) = token_vendor(&lower) {
            part_vendors |= v;
            out.media(extra & drm_cap);
        } else if lower == "cenc" || lower == "cbcs" {
            out.media(if lower == "cenc" { SIG_CENC } else { SIG_CBCS });
        } else if in_words(POS_TOKENS, &lower) {
            out.pos(ctx.in_drm_or_cap);
        } else if in_words(NEG_TOKENS, &lower) {
            part_neg = true;
            out.neg();
        } else if is_codec_token(&lower) {
            out.media(SIG_CODEC_VAL);
        } else if is_hdcp_token(&lower) || in_words(MEDIA_ENUM_WORDS, &lower) {
            out.media(0);
        } else {
            out.signals |= SIG_VETO;
            return;
        }
    }
    if part_neg {
        out.rejected |= part_vendors;
        out.flags = (out.flags & !(F_POS | F_MEDIA)) | F_OBJ_REJ;
    } else {
        out.supported |= part_vendors;
    }
}

fn seal_vendor_node(
    vendor: u32,
    ks: bool,
    words: &[String],
    empty: bool,
    child: &NodeOut,
    out: &mut NodeOut,
) {
    out.signals |= SIG_DRM_CAP_KEY;
    if has_word(words, "no not disable disabled unsupported") {
        if (child.flags & F_POS) != 0 {
            out.rejected |= vendor;
        }
        out.rejected |= child.rejected;
    } else if !ks && has_word(words, "hdcp hdr uhd version max min") {
        out.merge_child(child);
    } else if empty || child.is_rejected() {
        out.rejected |= vendor | child.rejected;
        out.signals |= SIG_SAW_NEG;
    } else if (child.flags & (F_POS | F_MEDIA)) != 0 || child.supported != 0 {
        out.supported |= vendor | (child.supported & !child.rejected);
        out.rejected |= child.rejected;
        out.flags |= F_MEDIA;
    }
}

fn walk_json(value: &Value, ctx: WalkCtx, out: &mut NodeOut) {
    match value {
        Value::Null => {}
        Value::Bool(_) if ctx.kind == FieldKind::Meta => {}
        Value::Number(n) => {
            if ctx.kind == FieldKind::Hdcp && is_hdcp_token(&n.to_string()) {
                out.media(0);
            } else if ctx.kind != FieldKind::Meta {
                out.signals |= SIG_VETO;
            }
        }
        Value::Bool(true) => out.pos(ctx.in_drm_or_cap),
        Value::Bool(false) => out.neg(),
        Value::String(s) => inspect_string(s, ctx, out),
        Value::Array(items) => {
            let (mut saw_neg, mut pos, mut any) = (false, (0u32, 0u32), (0u32, 0u32));
            for item in items {
                let mut e = NodeOut::default();
                walk_json(item, ctx, &mut e);
                if (e.signals & SIG_VETO) != 0 {
                    out.signals |= SIG_VETO;
                    return;
                }
                out.signals |= e.signals;
                out.rejected |= e.rejected;
                if e.is_rejected() {
                    saw_neg = true;
                } else {
                    let fl = e.flags & (F_POS | F_MEDIA);
                    any = (any.0 | e.supported, any.1 | fl);
                    if e.supported != 0 || fl == (F_POS | F_MEDIA) {
                        pos = (pos.0 | e.supported, pos.1 | fl);
                    }
                }
            }
            let (sup, fl) = if saw_neg { pos } else { any };
            out.supported |= sup;
            out.flags |= if saw_neg && sup == 0 && fl == 0 {
                F_NEG | F_OBJ_REJ
            } else {
                fl
            };
            if ctx.in_codec && items.is_empty() {
                out.signals |= SIG_MEDIA_DATA;
            }
        }
        Value::Object(map) => {
            let (mut obj_affirmed, mut obj_rejected) = (false, false);
            for (k, v) in map {
                if k.len() > MAX_KEY_BYTES {
                    out.signals |= SIG_VETO;
                    return;
                }
                let words = split_words(k);
                let ks = key_system_vendor(k);
                if ctx.in_drm_or_cap
                    && words == ["label"]
                    && matches!(v, Value::String(s) if s.is_empty())
                {
                    continue;
                }
                let session_types = ctx.in_drm_or_cap && is_eme_session_types(&words);
                if (!session_types && has_word(&words, AUTH_WORDS))
                    || has_word(&words, PREF_WORDS)
                    || is_malformed_key_system(k)
                    || (ks.is_none() && !session_types && !is_allowed_nested_key(&words))
                {
                    out.signals |= SIG_VETO;
                    return;
                }
                let (key_bits, next_kind) = key_context(ks, &words, ctx.kind);
                out.signals |= key_bits;
                let next = WalkCtx {
                    kind: next_kind,
                    in_drm_or_cap: ctx.in_drm_or_cap
                        || (key_bits & (SIG_DRM_KEY | SIG_CAP_KEY)) != 0,
                    in_codec: ctx.in_codec || (key_bits & SIG_CODEC_KEY) != 0,
                };
                let mut child = NodeOut::default();
                walk_json(v, next, &mut child);
                if (child.signals & SIG_VETO) != 0 {
                    out.signals |= SIG_VETO;
                    return;
                }
                match support_polarity(&words) {
                    Some(false) => {
                        out.signals |= child.signals & !(SIG_SAW_NEG | SIG_CENC);
                        out.rejected |= child.supported;
                        if child.supported == 0 && (child.flags & (F_POS | F_MEDIA)) != 0 {
                            obj_rejected = true;
                            out.signals |= SIG_SAW_NEG;
                        }
                        continue;
                    }
                    Some(true) => {
                        out.signals |= child.signals;
                        if (child.flags & (F_NEG | F_OBJ_REJ)) != 0 {
                            obj_rejected = true;
                            out.signals |= SIG_SAW_NEG;
                        }
                        obj_affirmed |= (child.flags & F_POS) != 0;
                    }
                    None => out.signals |= child.signals,
                }
                if let Some(vendor) = ks.or_else(|| vendor_of_words(&words)) {
                    let empty = matches!(v, Value::Null)
                        || matches!(v, Value::Array(a) if a.is_empty())
                        || matches!(v, Value::Object(m) if m.is_empty());
                    seal_vendor_node(vendor, ks.is_some(), &words, empty, &child, out);
                } else {
                    out.merge_child(&child);
                }
            }
            if obj_rejected {
                out.rejected |= out.supported;
                out.supported = 0;
                out.flags = F_NEG | F_OBJ_REJ;
            } else if obj_affirmed {
                out.flags |= F_POS;
            }
        }
    }
}

pub(super) fn classify(key: &str, value: &str) -> MediaSignals {
    if !(1..=MAX_KEY_BYTES).contains(&key.len()) {
        return MediaSignals::default();
    }
    let words = split_words(key);
    let ks = key_system_vendor(key);
    if has_word(&words, AUTH_WORDS)
        || has_word(&words, PREF_WORDS)
        || is_malformed_key_system(key)
        || (ks.is_none() && vendor_of_words(&words).is_some() && !is_allowed_nested_key(&words))
    {
        return MediaSignals::default();
    }
    let dedicated = ks.is_some()
        || is_drm_words(&words)
        || (has_word(&words, "watch media eme drm")
            && has_word(&words, "capability capabilities caps"));
    let over_budget = || MediaSignals {
        bits: if dedicated { SIG_DRM_CAP_KEY } else { 0 },
        ..MediaSignals::default()
    };
    if value.len() > MAX_JSON_BYTES {
        return over_budget();
    }
    let (base_bits, kind) = key_context(ks, &words, FieldKind::General);
    let ctx = WalkCtx {
        kind,
        in_drm_or_cap: (base_bits & (SIG_DRM_KEY | SIG_CAP_KEY)) != 0,
        in_codec: (base_bits & SIG_CODEC_KEY) != 0,
    };
    let (trimmed, mut out) = (value.trim(), NodeOut::default());
    if trimmed.starts_with(['{', '[', '"']) {
        match parse_unique_json(value) {
            ParsedJson::Ok(parsed) => walk_json(&parsed, ctx, &mut out),
            ParsedJson::BudgetExceeded => return over_budget(),
            ParsedJson::Malformed => return MediaSignals::default(),
        }
    } else if value.len() > MAX_PLAIN_BYTES {
        return over_budget();
    } else if matches!(trimmed, "true" | "false") {
        walk_json(&Value::Bool(trimmed == "true"), ctx, &mut out);
    } else {
        inspect_string(value, ctx, &mut out);
    }
    if (out.signals & SIG_VETO) != 0 {
        return MediaSignals::default();
    }
    let mut dst = NodeOut {
        signals: base_bits | out.signals,
        ..NodeOut::default()
    };
    if let Some(vendor) = ks.or_else(|| vendor_of_words(&words)) {
        let empty = matches!(trimmed, "null" | "[]" | "{}");
        seal_vendor_node(vendor, ks.is_some(), &words, empty, &out, &mut dst);
    } else {
        dst.merge_child(&out);
    }
    MediaSignals {
        bits: dst.signals & !SIG_VENDORS,
        supported: dst.supported,
        rejected: dst.rejected,
    }
}

pub fn is_engine_media_storage(key: &str, value: &str) -> bool {
    classify(key, value).is_engine_media_storage()
}

pub fn is_foreign_engine_drm_storage(engine: PageEngine, key: &str, value: &str) -> bool {
    classify(key, value).is_foreign_to(engine)
}
