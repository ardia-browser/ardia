use serde_json::Value;

use super::{flag, text};

pub const SITE_SETTINGS: [(&str, &str); 19] = [
    ("popups", "Pop-ups and redirects"),
    ("camera", "Camera"),
    ("microphone", "Microphone"),
    ("location", "Location"),
    ("notifications", "Notifications"),
    ("sound", "Sound"),
    ("autoplay", "Autoplay"),
    ("autoPictureInPicture", "Automatic Picture in Picture"),
    ("javascript", "JavaScript"),
    ("javascriptOptimizer", "JavaScript optimization"),
    ("images", "Images"),
    ("clipboard", "Clipboard"),
    ("automaticDownloads", "Automatic downloads"),
    ("cookies", "Cookies"),
    ("midi", "MIDI devices"),
    ("windowManagement", "Window management"),
    ("localFonts", "Fonts"),
    ("storageAccess", "Embedded content"),
    ("fileSystem", "File editing"),
];

pub const SITE_VALUES: [(&str, &str); 4] = [
    ("default", "Default"),
    ("allow", "Allow"),
    ("block", "Block"),
    ("ask", "Ask"),
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SiteSetting {
    pub kind: &'static str,
    pub label: &'static str,
    pub value: String,
    pub is_default: bool,
}

pub fn site_settings_of(value: &Value) -> Vec<SiteSetting> {
    SITE_SETTINGS
        .iter()
        .filter_map(|(kind, label)| {
            let entry = value.get(*kind)?;
            let value = text(entry, "value");
            if value.is_empty() {
                return None;
            }
            Some(SiteSetting {
                kind,
                label,
                value,
                is_default: flag(entry, "isDefault"),
            })
        })
        .collect()
}

pub fn site_label(origin: &str) -> String {
    origin
        .strip_prefix("https://")
        .or_else(|| origin.strip_prefix("http://"))
        .unwrap_or(origin)
        .to_owned()
}

pub fn effective_site_value(kind: &str, value: &str, block_autoplay_everywhere: bool) -> String {
    if kind == "autoplay" && block_autoplay_everywhere {
        return "block".to_owned();
    }
    value.to_owned()
}
