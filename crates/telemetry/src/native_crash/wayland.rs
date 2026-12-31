use std::collections::BTreeMap;

use serde_json::{Value, json};

const ERROR_NOTE: &str = "wayland_error";
const DESKTOP_NOTE: &str = "wayland_compositor";
const FULL_NOTE_BYTES: usize = 255;
const MAX_INTERFACE_BYTES: usize = 64;
const PROTOCOLS: [&str; 7] = ["wl_", "wp_", "xdg_", "zwp_", "zxdg_", "zwlr_", "org_kde_"];
const DESKTOPS: [&str; 4] = ["KDE", "GNOME", "sway", "Hyprland"];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WaylandFailure {
    pub kind: Option<&'static str>,
    pub interface: Option<String>,
    pub code: Option<u32>,
    pub desktop: Option<&'static str>,
}

impl WaylandFailure {
    pub(super) fn details(&self) -> [(String, Value); 4] {
        [
            ("crash_wayland_error_kind".to_owned(), json!(self.kind)),
            ("crash_wayland_interface".to_owned(), json!(self.interface)),
            ("crash_wayland_error_code".to_owned(), json!(self.code)),
            ("crash_wayland_desktop".to_owned(), json!(self.desktop)),
        ]
    }
}

struct Rejection<'a> {
    object: Option<&'a str>,
    code: u32,
}

fn from_chromium(line: &str) -> Option<Rejection<'_>> {
    let rest = line.strip_prefix("Fatal Wayland protocol error ")?;
    let (code, rest) = rest.split_once([' ', '.'])?;
    let object = rest
        .strip_prefix("on interface ")
        .and_then(|rest| rest.split_once(' '))
        .map(|(object, _)| object);
    Some(Rejection {
        object,
        code: code.parse().ok()?,
    })
}

fn from_libwayland(line: &str) -> Option<Rejection<'_>> {
    let (object, rest) = line.split_once(": error ")?;
    let destroyed = object == "[destroyed object]";
    if !destroyed && object.contains(' ') {
        return None;
    }
    let (code, _) = rest.split_once(':')?;
    Some(Rejection {
        object: object.split(['#', '@']).next().filter(|_| !destroyed),
        code: code.parse().ok()?,
    })
}

fn interface_name(object: &str) -> String {
    let known = PROTOCOLS.iter().any(|prefix| object.starts_with(prefix))
        && object.len() <= MAX_INTERFACE_BYTES
        && object
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_');
    if known { object } else { "other" }.to_owned()
}

fn desktop_name(value: &str) -> &'static str {
    value
        .split(':')
        .find_map(|part| {
            DESKTOPS
                .into_iter()
                .find(|desktop| part.eq_ignore_ascii_case(desktop))
        })
        .unwrap_or("other")
}

pub(super) fn failure(notes: &BTreeMap<String, String>) -> WaylandFailure {
    let desktop = notes.get(DESKTOP_NOTE).map(|value| desktop_name(value));
    let Some(note) = notes.get(ERROR_NOTE) else {
        return WaylandFailure {
            desktop,
            ..WaylandFailure::default()
        };
    };
    let rejection = note
        .lines()
        .rev()
        .find_map(|line| from_chromium(line).or_else(|| from_libwayland(line)));
    match rejection {
        Some(Rejection { object, code }) => WaylandFailure {
            kind: Some("protocol"),
            interface: object.map(interface_name),
            code: Some(code),
            desktop,
        },
        None => WaylandFailure {
            kind: (note.len() < FULL_NOTE_BYTES).then_some("connection"),
            desktop,
            ..WaylandFailure::default()
        },
    }
}
