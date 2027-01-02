use super::appearance::BoostAppearance;
use super::number::number;
use serde_json::{Value, json};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BoostColors {
    pub hue: f64,
    pub saturation: f64,
    pub offset: f64,
    pub invert: bool,
    pub original_saturation: f64,
    pub contrast: f64,
    pub brightness: f64,
    pub appearance: Option<BoostAppearance>,
}

impl Default for BoostColors {
    fn default() -> Self {
        BoostColors {
            hue: 210.0,
            saturation: 0.6,
            offset: 30.0,
            invert: false,
            original_saturation: 0.5,
            contrast: 0.5,
            brightness: 0.0,
            appearance: None,
        }
    }
}

impl BoostColors {
    pub fn to_value(&self) -> Value {
        json!({
            "hue": number(self.hue),
            "saturation": number(self.saturation),
            "offset": number(self.offset),
            "invert": self.invert,
            "originalSaturation": number(self.original_saturation),
            "contrast": number(self.contrast),
            "brightness": number(self.brightness),
            "appearance": self.appearance.map(BoostAppearance::as_str),
        })
    }
}
