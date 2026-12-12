use super::appearance::BoostAppearance;
use super::boost::{BOOST_FONTS, Boost};
use super::colors::BoostColors;
use super::engine_boost::{EngineBoost, fit_engine_list, list_json};
use super::font_face::{FontFace, FontFaces, faces_for};
use super::text::cmp_utf16;
use super::valid::{boostable_domain, safe_selector};

const MAX_ENGINE_ID_BYTES: usize = 128;
const MAX_ENGINE_DOMAIN_BYTES: usize = 253;

const TEXT_ONLY: &str = "*:not(i, .material-symbols-outlined, .material-icons)";

fn clamp(n: f64, low: f64, high: f64) -> f64 {
    high.min(low.max(n))
}

fn quoted(family: &str) -> String {
    let mut out = String::from("\"");
    for c in family.chars() {
        if c == '\\' || c == '"' {
            out.push('\\');
        }
        out.push(c);
    }
    out.push('"');
    out
}

pub fn color_matrix(colors: &BoostColors) -> Vec<f64> {
    let primary = colors.hue / 360.0;
    let secondary = (colors.hue + colors.offset) / 360.0;
    let spread = clamp(colors.saturation, 0.0, 1.0) * (1.0 - colors.contrast) * 0.2;
    let shift = 0.2 * clamp(colors.brightness, -1.0, 1.0);
    let lightness = if colors.invert {
        [0.0, 0.0, 3.0 * spread - 1.0, 0.0, 1.0 - spread + shift]
    } else {
        [0.0, 0.0, 1.0 - 3.0 * spread, 0.0, 2.0 * spread + shift]
    };
    let mut matrix = vec![
        0.0,
        0.0,
        primary - secondary,
        0.0,
        secondary,
        0.0,
        colors.original_saturation,
        0.0,
        0.0,
        (1.0 - colors.original_saturation) * colors.saturation,
    ];
    matrix.extend(lightness);
    matrix.extend([0.0, 0.0, 0.0, 1.0, 0.0]);
    matrix
}

fn font_face_rule(family: &str, face: &FontFace) -> String {
    format!(
        "@font-face{{font-family:{};font-style:normal;font-weight:{};src:url(data:font/woff2;base64,{}) format(\"woff2\");}}",
        quoted(family),
        face.weight,
        face.data
    )
}

pub fn boost_stylesheet(boost: &Boost, faces: &[FontFace]) -> String {
    let font = boost.font.as_deref().filter(|font| !font.is_empty());
    let mut rules: Vec<String> = font
        .map(|font| {
            faces
                .iter()
                .map(|face| font_face_rule(font, face))
                .collect()
        })
        .unwrap_or_default();
    rules.extend(
        boost
            .zaps
            .iter()
            .filter(|zap| safe_selector(zap))
            .map(|zap| format!("{zap}{{display:none !important;}}")),
    );
    if let Some(font) = font
        && (!faces.is_empty() || BOOST_FONTS.contains(&font))
    {
        rules.push(format!(
            "{TEXT_ONLY}{{font-family:{} !important;}}",
            quoted(font)
        ));
    }
    if let Some(transform) = boost.text_case.transform() {
        rules.push(format!(
            "{TEXT_ONLY}{{text-transform:{transform} !important;}}"
        ));
    }
    if !boost.css.is_empty() {
        rules.push(boost.css.clone());
    }
    rules.join("\n")
}

pub fn compile_boost(boost: &Boost, faces: &[FontFace]) -> EngineBoost {
    let compiled = EngineBoost {
        id: boost.id.clone(),
        domain: boost.domain.clone(),
        subdomains: boost.subdomains,
        css: boost_stylesheet(boost, faces),
        js: boost.js.clone(),
        zoom: boost.size,
        color: boost.colors.as_ref().map(color_matrix),
        scheme: boost
            .colors
            .and_then(|colors| colors.appearance)
            .map(|appearance| u8::from(appearance == BoostAppearance::Dark)),
    };
    if !faces.is_empty() && !compiled.fits() {
        return compile_boost(boost, &[]);
    }
    compiled
}

pub fn compile_with_fonts(boost: &Boost, fonts: &dyn FontFaces) -> EngineBoost {
    compile_boost(boost, &faces_for(fonts, boost.font.as_deref()))
}

pub fn engine_list(boosts: &[Boost], fonts: &dyn FontFaces) -> Vec<EngineBoost> {
    let mut enabled: Vec<&Boost> = boosts
        .iter()
        .filter(|boost| {
            boost.enabled
                && boost.id.len() <= MAX_ENGINE_ID_BYTES
                && boost.domain.len() <= MAX_ENGINE_DOMAIN_BYTES
                && boostable_domain(&boost.domain)
        })
        .collect();
    enabled.sort_by(|a, b| cmp_utf16(&a.id, &b.id));
    fit_engine_list(
        enabled
            .into_iter()
            .map(|boost| compile_with_fonts(boost, fonts))
            .filter(EngineBoost::fits)
            .collect(),
    )
}

pub fn engine_json(boosts: &[Boost], fonts: &dyn FontFaces) -> String {
    list_json(&engine_list(boosts, fonts))
}
