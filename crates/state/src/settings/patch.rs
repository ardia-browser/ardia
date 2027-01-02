use serde::Serialize;
use serde_json::Value;

use super::{Settings, to_json};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SettingsPatch(pub Vec<(String, Value)>);

impl SettingsPatch {
    pub fn reset_pip_captions() -> Self {
        let defaults = Settings::default();
        Self::new()
            .set("pipCaptionSize", defaults.pip_caption_size)
            .set("pipCaptionOpacity", defaults.pip_caption_opacity)
            .set("pipCaptionWeight", defaults.pip_caption_weight)
            .set("pipCaptionPosition", defaults.pip_caption_position)
            .set("pipCaptionLines", defaults.pip_caption_lines)
    }

    pub fn new() -> Self {
        SettingsPatch(Vec::new())
    }

    pub fn set(mut self, key: &str, value: impl Serialize) -> Self {
        self.0.retain(|(k, _)| k != key);
        self.0.push((key.to_owned(), to_json(&value)));
        self
    }

    pub fn keys(&self) -> impl Iterator<Item = &str> {
        self.0.iter().map(|(k, _)| k.as_str())
    }

    pub fn contains(&self, key: &str) -> bool {
        self.0.iter().any(|(k, _)| k == key)
    }

    pub fn get(&self, key: &str) -> Option<&Value> {
        self.0.iter().find(|(k, _)| k == key).map(|(_, v)| v)
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}
