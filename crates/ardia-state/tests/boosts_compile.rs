use ardia_state::boosts::{
    Boost, BoostAppearance, BoostCase, BoostColors, EngineBoost, FontFace, FontFaces,
    MAX_ENGINE_BOOSTS, MAX_ENGINE_SOURCE_BYTES, NoFonts, boost_stylesheet, color_matrix,
    compile_boost, engine_json, engine_list, fit_engine_list, google_fonts, is_google_family,
};
use serde_json::{Value, json};

fn boost(id: &str, domain: &str) -> Boost {
    Boost::blank(id.into(), domain, 1.0)
}

fn colors() -> BoostColors {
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

struct Cached(Vec<FontFace>);

impl FontFaces for Cached {
    fn cached(&self, _family: &str) -> Vec<FontFace> {
        self.0.clone()
    }
}

fn face(data: &str) -> FontFace {
    FontFace {
        weight: "400".into(),
        data: data.into(),
    }
}

#[test]
fn a_plain_boost_compiles_to_an_empty_stylesheet_and_no_colour() {
    let compiled = compile_boost(&boost("a", "example.com"), &[]);
    assert_eq!(compiled.css, "");
    assert_eq!(compiled.color, None);
    assert_eq!(compiled.scheme, None);
    assert_eq!(compiled.zoom, 100);
}

#[test]
fn engine_json_keeps_the_key_order_the_engine_reads() {
    let mut full = boost("a", "example.com");
    full.colors = Some(BoostColors {
        appearance: Some(BoostAppearance::Dark),
        ..colors()
    });
    let json = compile_boost(&full, &[]).json();
    let keys: Vec<String> = serde_json::from_str::<Value>(&json)
        .unwrap()
        .as_object()
        .unwrap()
        .keys()
        .cloned()
        .collect();
    assert_eq!(
        keys,
        [
            "id",
            "domain",
            "subdomains",
            "css",
            "js",
            "zoom",
            "color",
            "scheme"
        ]
    );
}

#[test]
fn the_colour_matrix_follows_the_hue_offset_and_invert_switch() {
    let matrix = color_matrix(&colors());
    assert_eq!(matrix.len(), 20);
    assert!((matrix[4] - 240.0 / 360.0).abs() < 1e-12);
    assert!((matrix[2] - (210.0 - 240.0) / 360.0).abs() < 1e-12);
    assert_eq!(matrix[6], 0.5);
    assert!((matrix[9] - 0.5 * 0.6).abs() < 1e-12);
    assert_eq!(&matrix[15..], [0.0, 0.0, 0.0, 1.0, 0.0]);
    let spread = 0.6 * 0.5 * 0.2;
    assert!((matrix[12] - (1.0 - 3.0 * spread)).abs() < 1e-12);
    assert!((matrix[14] - 2.0 * spread).abs() < 1e-12);
    let inverted = color_matrix(&BoostColors {
        invert: true,
        ..colors()
    });
    assert!((inverted[12] - (3.0 * spread - 1.0)).abs() < 1e-12);
    assert!((inverted[14] - (1.0 - spread)).abs() < 1e-12);
}

#[test]
fn the_scheme_follows_the_appearance() {
    for (appearance, scheme) in [
        (Some(BoostAppearance::Dark), Some(1)),
        (Some(BoostAppearance::Light), Some(0)),
        (None, None),
    ] {
        let mut boost = boost("a", "example.com");
        boost.colors = Some(BoostColors {
            appearance,
            ..colors()
        });
        assert_eq!(compile_boost(&boost, &[]).scheme, scheme);
    }
}

#[test]
fn zaps_text_case_and_css_stack_in_order() {
    let mut boost = boost("a", "example.com");
    boost.zaps = vec![
        ".ad".into(),
        ".x{}body{display:none}".into(),
        "#banner".into(),
    ];
    boost.text_case = BoostCase::Upper;
    boost.css = "body{color:red}".into();
    let sheet = boost_stylesheet(&boost, &[]);
    let rules: Vec<&str> = sheet.split('\n').collect();
    assert_eq!(rules[0], ".ad{display:none !important;}");
    assert_eq!(rules[1], "#banner{display:none !important;}");
    assert!(rules[2].ends_with("{text-transform:uppercase !important;}"));
    assert_eq!(rules[3], "body{color:red}");
    assert_eq!(rules.len(), 4);
}

#[test]
fn a_built_in_font_needs_no_face_and_an_unloaded_web_font_adds_nothing() {
    let mut boost = boost("a", "example.com");
    boost.font = Some("Charter".into());
    assert!(boost_stylesheet(&boost, &[]).contains("font-family:\"Charter\" !important"));
    boost.font = Some("Playfair Display".into());
    assert_eq!(boost_stylesheet(&boost, &[]), "");
    let sheet = boost_stylesheet(&boost, &[face("AAAA")]);
    assert!(sheet.starts_with("@font-face{font-family:\"Playfair Display\";"));
    assert!(sheet.contains("src:url(data:font/woff2;base64,AAAA)"));
    assert!(sheet.contains("font-family:\"Playfair Display\" !important"));
}

#[test]
fn a_font_name_is_escaped_inside_its_quotes() {
    let mut boost = boost("a", "example.com");
    boost.font = Some("Charter".into());
    let sheet = boost_stylesheet(&boost, &[]);
    assert!(!sheet.contains("\\\""));
}

#[test]
fn a_font_too_big_for_the_engine_falls_back_to_a_plain_stylesheet() {
    let mut boost = boost("a", "example.com");
    boost.font = Some("Playfair Display".into());
    let big = face(&"A".repeat(MAX_ENGINE_SOURCE_BYTES + 1));
    let compiled = compile_boost(&boost, &[big]);
    assert!(compiled.fits());
    assert_eq!(compiled.css, "");
}

#[test]
fn only_enabled_boosts_reach_the_engine_sorted_by_id() {
    let mut off = boost("b", "example.com");
    off.enabled = false;
    let list = [
        boost("c", "c.com"),
        off,
        boost("a", "a.com"),
        boost("B", "b.com"),
    ];
    let ids: Vec<String> = engine_list(&list, &NoFonts)
        .into_iter()
        .map(|boost| boost.id)
        .collect();
    assert_eq!(ids, ["B", "a", "c"]);
}

#[test]
fn ids_sort_by_utf16_code_unit() {
    let list = [boost("\u{1f600}", "a.com"), boost("\u{ffff}", "b.com")];
    let ids: Vec<String> = engine_list(&list, &NoFonts)
        .into_iter()
        .map(|boost| boost.id)
        .collect();
    assert_eq!(ids, ["\u{1f600}", "\u{ffff}"]);
}

#[test]
fn an_empty_list_is_an_empty_array() {
    assert_eq!(engine_json(&[], &NoFonts), "[]");
    let mut off = boost("a", "a.com");
    off.enabled = false;
    assert_eq!(engine_json(&[off], &NoFonts), "[]");
}

#[test]
fn entries_the_engine_would_reject_are_left_out_of_the_list() {
    let mut oversize = boost("big", "a.com");
    oversize.css = "a".repeat(MAX_ENGINE_SOURCE_BYTES + 1);
    let mut bad_domain = boost("bad", "co.uk");
    bad_domain.domain = "co.uk".into();
    let long_id = boost(&"i".repeat(129), "a.com");
    let good = boost("ok", "a.com");
    let ids: Vec<String> = engine_list(&[oversize, bad_domain, long_id, good], &NoFonts)
        .into_iter()
        .map(|boost| boost.id)
        .collect();
    assert_eq!(ids, ["ok"]);
}

#[test]
fn a_list_past_the_engine_cap_is_trimmed() {
    let list: Vec<EngineBoost> = (0..MAX_ENGINE_BOOSTS + 5)
        .map(|n| compile_boost(&boost(&format!("{n:05}"), "a.com"), &[]))
        .collect();
    let fitted = fit_engine_list(list);
    assert_eq!(fitted.len(), MAX_ENGINE_BOOSTS);
    assert_eq!(fitted[0].id, "00000");
}

#[test]
fn a_cached_web_font_is_inlined_for_a_boost_that_uses_it() {
    let mut boost = boost("a", "a.com");
    boost.font = Some("Playfair Display".into());
    let fonts = Cached(vec![face("AAAA")]);
    let compiled: Value = serde_json::from_str(&engine_json(&[boost], &fonts)).unwrap();
    assert!(compiled[0]["css"].as_str().unwrap().contains("base64,AAAA"));
    assert_eq!(compiled[0]["domain"], json!("a.com"));
}

#[test]
fn the_google_font_list_is_whole_and_unique() {
    let fonts: Vec<&str> = google_fonts().collect();
    assert!(fonts.len() > 1500);
    assert!(fonts.contains(&"Roboto"));
    assert!(fonts.iter().all(|font| is_google_family(font)));
    let mut sorted = fonts.clone();
    sorted.sort_unstable();
    sorted.dedup();
    assert_eq!(sorted.len(), fonts.len());
}
