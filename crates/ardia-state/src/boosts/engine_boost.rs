use super::number::number;
use serde_json::{Value, json};

pub const MAX_ENGINE_SOURCE_BYTES: usize = 1024 * 1024;
pub const MAX_ENGINE_BOOSTS: usize = 1000;
pub const MAX_ENGINE_LIST_BYTES: usize = 32 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq)]
pub struct EngineBoost {
    pub id: String,
    pub domain: String,
    pub subdomains: bool,
    pub css: String,
    pub js: String,
    pub zoom: u32,
    pub color: Option<Vec<f64>>,
    pub scheme: Option<u8>,
}

impl EngineBoost {
    pub fn to_value(&self) -> Value {
        json!({
            "id": self.id,
            "domain": self.domain,
            "subdomains": self.subdomains,
            "css": self.css,
            "js": self.js,
            "zoom": self.zoom,
            "color": self.color.as_ref().map(|matrix| matrix.iter().map(|n| number(*n)).collect::<Vec<_>>()),
            "scheme": self.scheme,
        })
    }

    pub fn json(&self) -> String {
        self.to_value().to_string()
    }

    pub fn fits(&self) -> bool {
        self.css.len() <= MAX_ENGINE_SOURCE_BYTES && self.js.len() <= MAX_ENGINE_SOURCE_BYTES
    }
}

pub fn fit_engine_list(boosts: Vec<EngineBoost>) -> Vec<EngineBoost> {
    let mut kept: Vec<EngineBoost> = Vec::new();
    let mut bytes = 2;
    for boost in boosts {
        if kept.len() >= MAX_ENGINE_BOOSTS {
            break;
        }
        let next = bytes + boost.json().len() + usize::from(!kept.is_empty());
        if next > MAX_ENGINE_LIST_BYTES {
            continue;
        }
        bytes = next;
        kept.push(boost);
    }
    kept
}

pub fn list_json(boosts: &[EngineBoost]) -> String {
    Value::Array(boosts.iter().map(EngineBoost::to_value).collect()).to_string()
}
