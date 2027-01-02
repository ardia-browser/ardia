mod appearance;
mod boost;
mod colors;
mod compile;
mod engine_boost;
mod font_face;
mod list;
mod matching;
mod number;
mod patch;
mod persist;
mod share;
mod share_codec;
mod text;
mod text_case;
mod valid;

pub use appearance::BoostAppearance;
pub use boost::{BOOST_FONTS, BOOST_SIZES, Boost, new_boost_id};
pub use colors::BoostColors;
pub use compile::{
    boost_stylesheet, color_matrix, compile_boost, compile_with_fonts, engine_json, engine_list,
};
pub use engine_boost::{
    EngineBoost, MAX_ENGINE_BOOSTS, MAX_ENGINE_LIST_BYTES, MAX_ENGINE_SOURCE_BYTES,
    fit_engine_list, list_json,
};
pub use font_face::{FontFace, FontFaces, NoFonts, faces_for, google_fonts, is_google_family};
pub use list::{Boosts, VERSION, document_name};
pub use matching::{EVERY_SITE, bare_host, boost_domain, host_matches};
pub use patch::BoostPatch;
pub use persist::{load, save};
pub use share::{
    BOOST_SHARED, MAX_SHARE_CODE_LENGTH, MAX_SHARE_CSS, MAX_SHARE_NAME, MAX_SHARE_SELECTOR,
    MAX_SHARE_ZAPS, SHARE_LINK_BASE, SHARE_PREFIX, SHARE_VERSION, boost_code_from_link,
    decode_boost, encode_boost, share_link,
};
pub use share_codec::MAX_SHARE_JSON_BYTES;
pub use text_case::BoostCase;
pub use valid::{
    boostable_domain, importable_css, safe_selector, valid_boost, valid_colors, within_source_limit,
};

pub fn boosts_for_host<'a>(boosts: &'a [Boost], host: &str) -> Vec<&'a Boost> {
    boosts
        .iter()
        .filter(|boost| boost.enabled && host_matches(&boost.domain, boost.subdomains, host))
        .collect()
}

impl Boost {
    pub fn matches_host(&self, host: &str) -> bool {
        host_matches(&self.domain, self.subdomains, host)
    }
}
