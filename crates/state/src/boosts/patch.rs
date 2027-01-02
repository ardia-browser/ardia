use super::boost::Boost;
use super::colors::BoostColors;
use super::text_case::BoostCase;
use super::valid::within_source_limit;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct BoostPatch {
    pub name: Option<String>,
    pub author: Option<String>,
    pub domain: Option<String>,
    pub subdomains: Option<bool>,
    pub enabled: Option<bool>,
    pub colors: Option<Option<BoostColors>>,
    pub font: Option<Option<String>>,
    pub size: Option<u32>,
    pub text_case: Option<BoostCase>,
    pub zaps: Option<Vec<String>>,
    pub css: Option<String>,
    pub js: Option<String>,
}

impl BoostPatch {
    pub fn enabled(enabled: bool) -> BoostPatch {
        BoostPatch {
            enabled: Some(enabled),
            ..BoostPatch::default()
        }
    }

    pub fn reset() -> BoostPatch {
        BoostPatch {
            colors: Some(None),
            font: Some(None),
            size: Some(100),
            text_case: Some(BoostCase::None),
            zaps: Some(Vec::new()),
            css: Some(String::new()),
            js: Some(String::new()),
            ..BoostPatch::default()
        }
    }

    pub fn adds_zaps(&self, boost: &Boost) -> bool {
        self.zaps
            .as_ref()
            .is_some_and(|zaps| zaps.len() > boost.zaps.len())
    }

    pub fn applied(&self, boost: &Boost, modified: f64) -> Boost {
        let next = Boost {
            name: self.name.clone().unwrap_or_else(|| boost.name.clone()),
            author: self.author.clone().unwrap_or_else(|| boost.author.clone()),
            domain: self.domain.clone().unwrap_or_else(|| boost.domain.clone()),
            subdomains: self.subdomains.unwrap_or(boost.subdomains),
            enabled: self.enabled.unwrap_or(boost.enabled),
            colors: self.colors.unwrap_or(boost.colors),
            font: self.font.clone().unwrap_or_else(|| boost.font.clone()),
            size: self.size.unwrap_or(boost.size),
            text_case: self.text_case.unwrap_or(boost.text_case),
            zaps: self.zaps.clone().unwrap_or_else(|| boost.zaps.clone()),
            css: self.css.clone().unwrap_or_else(|| boost.css.clone()),
            js: self.js.clone().unwrap_or_else(|| boost.js.clone()),
            modified,
            id: boost.id.clone(),
        };
        if within_source_limit(&next.css, &next.js) {
            next
        } else {
            boost.clone()
        }
    }
}
