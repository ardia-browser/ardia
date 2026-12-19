use ardia_state::boosts::{
    Boost, BoostAppearance, BoostCase, BoostColors, SHARE_PREFIX, boost_code_from_link,
    decode_boost, encode_boost, share_link,
};
use serde_json::{Value, json};

const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

fn boost() -> Boost {
    Boost {
        id: "b1".into(),
        name: "Night paper".into(),
        author: "Logan".into(),
        domain: "example.com".into(),
        subdomains: true,
        enabled: false,
        colors: Some(BoostColors {
            hue: 210.0,
            saturation: 0.6,
            offset: 30.0,
            invert: true,
            original_saturation: 0.5,
            contrast: 0.4,
            brightness: -0.25,
            appearance: Some(BoostAppearance::Dark),
        }),
        font: Some("Charter".into()),
        size: 110,
        text_case: BoostCase::Title,
        zaps: vec![".ad-banner".into(), "#cookie-wall".into()],
        css: "body { max-width: 40em; margin: 0 auto; }\n".repeat(20),
        js: String::new(),
        modified: 123.0,
    }
}

fn encode_literals(bytes: &[u8]) -> String {
    let mut literal = Vec::new();
    for run in bytes.chunks(128) {
        literal.push((run.len() - 1) as u8);
        literal.extend_from_slice(run);
    }
    encode_base64(&literal)
}

fn encode_base64(bytes: &[u8]) -> String {
    let mut text = String::new();
    for start in (0..bytes.len()).step_by(3) {
        let at = |k: usize| u32::from(bytes.get(start + k).copied().unwrap_or(0));
        let chunk = (at(0) << 16) | (at(1) << 8) | at(2);
        for k in 0..4.min(bytes.len() - start + 1) {
            text.push(char::from(
                ALPHABET[((chunk >> (18 - 6 * k)) & 63) as usize],
            ));
        }
    }
    text
}

fn code_for(data: &Value) -> String {
    format!(
        "{SHARE_PREFIX}{}",
        encode_literals(data.to_string().as_bytes())
    )
}

fn shared(patch: Value) -> Value {
    let mut data = json!({
        "name": "Night paper", "author": "Logan", "domain": "example.com", "subdomains": true,
        "colors": colors_json(), "font": "Charter", "size": 110, "textCase": "title",
        "zaps": [".ad-banner", "#cookie-wall"],
        "css": "body { max-width: 40em; margin: 0 auto; }\n".repeat(20),
    });
    for (key, value) in patch.as_object().unwrap() {
        data[key] = value.clone();
    }
    data
}

fn colors_json() -> Value {
    json!({ "hue": 210, "saturation": 0.6, "offset": 30, "invert": true,
        "originalSaturation": 0.5, "contrast": 0.4, "brightness": -0.25, "appearance": "dark" })
}

fn refused(data: &Value) -> String {
    decode_boost(&code_for(data)).expect_err(&data.to_string())
}

#[test]
fn a_boost_survives_the_round_trip_without_its_id_enabled_flag_or_modified_time() {
    let original = boost();
    let code = encode_boost(&original).unwrap();
    assert!(code.starts_with("ardia-boost:1:"));
    let decoded = decode_boost(&code).unwrap();
    assert_eq!(decoded.name, original.name);
    assert_eq!(decoded.author, original.author);
    assert_eq!(decoded.domain, original.domain);
    assert_eq!(decoded.subdomains, original.subdomains);
    assert_eq!(decoded.colors, original.colors);
    assert_eq!(decoded.font, original.font);
    assert_eq!(decoded.size, original.size);
    assert_eq!(decoded.text_case, original.text_case);
    assert_eq!(decoded.zaps, original.zaps);
    assert_eq!(decoded.css, original.css);
    assert_eq!(decoded.js, "");
}

#[test]
fn a_boost_with_no_colours_font_or_zaps_round_trips() {
    let mut plain = boost();
    plain.colors = None;
    plain.font = None;
    plain.zaps.clear();
    plain.css.clear();
    plain.size = 100;
    plain.text_case = BoostCase::None;
    plain.author.clear();
    plain.subdomains = false;
    let decoded = decode_boost(&encode_boost(&plain).unwrap()).unwrap();
    assert_eq!(decoded.colors, None);
    assert_eq!(decoded.font, None);
    assert!(decoded.zaps.is_empty());
    assert_eq!(decoded.author, "");
}

#[test]
fn repeated_css_gets_smaller() {
    let mut big = boost();
    big.css = "a { color: red; }\n".repeat(500);
    assert!(encode_boost(&big).unwrap().len() < big.css.len() / 10);
}

#[test]
fn random_text_round_trips_through_the_compressor() {
    let mut seed: u64 = 7;
    let mut next = || {
        seed = (seed * 1_103_515_245 + 12345) & 0x7fff_ffff;
        seed as usize
    };
    for _ in 0..40 {
        let count = next() % 400;
        let spaced = next() % 2 == 1;
        let mut css = String::new();
        for n in 0..count {
            let word = ["div", "span", "\u{e9}", "\u{1f600}", ".a-b", "{", "}"];
            let pick = next() % 8;
            css.push_str(
                &word
                    .get(pick)
                    .map_or_else(|| (next() % 50).to_string(), |w| (*w).to_owned()),
            );
            if spaced && n + 1 < count {
                css.push(' ');
            }
        }
        let mut original = boost();
        original.css = css.clone();
        let decoded = decode_boost(&encode_boost(&original).unwrap()).unwrap();
        assert_eq!(decoded.css, css);
    }
}

#[test]
fn a_boost_with_javascript_cannot_be_shared() {
    let mut scripted = boost();
    scripted.js = "alert(1)".into();
    assert_eq!(encode_boost(&scripted), None);
}

#[test]
fn the_share_link_carries_the_code_in_the_fragment() {
    let code = encode_boost(&boost()).unwrap();
    assert_eq!(share_link(&code), format!("https://ardia.dev/boost#{code}"));
    assert_eq!(
        boost_code_from_link(&share_link(&code)),
        Some(code.as_str())
    );
    assert_eq!(boost_code_from_link("https://ardia.dev/arc"), None);
    assert_eq!(
        decode_boost(&share_link(&code)).unwrap().name,
        "Night paper"
    );
    let spaced = format!("  {}\n{} ", &code[..20], &code[20..]);
    assert_eq!(decode_boost(&spaced).unwrap().name, "Night paper");
}

#[test]
fn bad_codes_give_a_plain_error_and_never_panic() {
    let code = encode_boost(&boost()).unwrap();
    let tail = &code[SHARE_PREFIX.len()..];
    let long_run = format!("ardia-boost:1:{}", "_".repeat(200_000));
    let bad = [
        String::new(),
        "   ".into(),
        "hello".into(),
        "ardia-boost:".into(),
        "ardia-boost:1:".into(),
        "ardia-boost:1:!!!!".into(),
        "ardia-boost:1:A".into(),
        format!("ardia-boost:2:{tail}"),
        "ardia-boost:x:abcd".into(),
        code[..code.len() - 10].to_owned(),
        format!("{}A{}", &code[..30], &code[31..]),
        format!("{code}AAAA"),
        format!("ardia-boost:1:{}", "A".repeat(400)),
        long_run,
        "setup1-abc".into(),
        "ardia-boost:1:\u{e9}\u{e9}\u{e9}\u{e9}".into(),
    ];
    for text in bad {
        let error = decode_boost(&text).expect_err(&text[..text.len().min(40)]);
        assert!(!error.is_empty());
    }
}

#[test]
fn a_newer_version_asks_for_an_update() {
    assert!(
        decode_boost("ardia-boost:2:abcd")
            .unwrap_err()
            .contains("newer Ardia")
    );
}

#[test]
fn a_code_that_expands_past_the_cap_is_refused() {
    let mut bomb = vec![0u8, 0x41];
    for _ in 0..5000 {
        bomb.extend([0xff, 0, 1]);
    }
    assert!(decode_boost(&format!("{SHARE_PREFIX}{}", encode_base64(&bomb))).is_err());
}

#[test]
fn a_js_field_is_never_accepted() {
    for js in ["alert(1)", ""] {
        let error = refused(&shared(json!({ "js": js })));
        assert!(error.contains("JavaScript"), "{error}");
    }
}

#[test]
fn every_field_is_checked() {
    let long_zaps: Vec<String> = (0..101).map(|n| format!(".z{n}")).collect();
    let cases = [
        json!({ "name": 5 }),
        json!({ "name": "x".repeat(101) }),
        json!({ "name": "a\nb" }),
        json!({ "author": null }),
        json!({ "domain": "Example.com" }),
        json!({ "domain": "exa mple.com" }),
        json!({ "domain": "" }),
        json!({ "domain": format!("{}.com", "a".repeat(260)) }),
        json!({ "domain": "https://example.com" }),
        json!({ "domain": "*.example.com" }),
        json!({ "domain": "**" }),
        json!({ "subdomains": "yes" }),
        json!({ "colors": {} }),
        json!({ "colors": { "hue": 400, "saturation": 0.6, "offset": 30, "invert": true,
            "originalSaturation": 0.5, "contrast": 0.4, "brightness": -0.25, "appearance": "dark" } }),
        json!({ "colors": { "hue": 210, "saturation": -0.1, "offset": 30, "invert": true,
            "originalSaturation": 0.5, "contrast": 0.4, "brightness": -0.25, "appearance": "dark" } }),
        json!({ "colors": { "hue": 210, "saturation": 0.6, "offset": 30, "invert": true,
            "originalSaturation": 0.5, "contrast": 0.4, "brightness": 2, "appearance": "dark" } }),
        json!({ "colors": { "hue": 210, "saturation": 0.6, "offset": 30, "invert": true,
            "originalSaturation": 0.5, "contrast": "1", "brightness": -0.25, "appearance": "dark" } }),
        json!({ "colors": { "hue": 210, "saturation": 0.6, "offset": 30, "invert": 1,
            "originalSaturation": 0.5, "contrast": 0.4, "brightness": -0.25, "appearance": "dark" } }),
        json!({ "colors": { "hue": 210, "saturation": 0.6, "offset": 30, "invert": true,
            "originalSaturation": 0.5, "contrast": 0.4, "brightness": -0.25, "appearance": "auto" } }),
        json!({ "colors": { "hue": 210, "saturation": 0.6, "offset": 30, "invert": true,
            "originalSaturation": 0.5, "contrast": 0.4, "brightness": -0.25, "appearance": "dark", "extra": 1 } }),
        json!({ "colors": [] }),
        json!({ "font": "Comic\"Sans" }),
        json!({ "font": "Comic;}Sans" }),
        json!({ "font": " Comic" }),
        json!({ "font": "x".repeat(61) }),
        json!({ "font": 5 }),
        json!({ "size": 120 }),
        json!({ "size": "110" }),
        json!({ "textCase": "shout" }),
        json!({ "zaps": "a" }),
        json!({ "zaps": [5] }),
        json!({ "zaps": [""] }),
        json!({ "zaps": ["x".repeat(501)] }),
        json!({ "zaps": long_zaps }),
        json!({ "css": 5 }),
        json!({ "css": "a".repeat(50_001) }),
        json!({ "extra": true }),
        json!({ "id": "b1" }),
        json!({ "enabled": true }),
        json!({ "modified": 1 }),
    ];
    for patch in cases {
        let error = refused(&shared(patch.clone()));
        assert!(!error.is_empty(), "{patch}");
    }
}

#[test]
fn a_missing_colours_field_or_other_key_is_refused() {
    for key in [
        "name",
        "author",
        "domain",
        "subdomains",
        "colors",
        "font",
        "size",
        "textCase",
        "zaps",
        "css",
    ] {
        let mut data = shared(json!({}));
        data.as_object_mut().unwrap().remove(key);
        assert!(decode_boost(&code_for(&data)).is_err(), "{key}");
    }
}

#[test]
fn an_every_site_boost_round_trips() {
    let mut every = boost();
    every.domain = "*".into();
    every.subdomains = false;
    assert_eq!(
        decode_boost(&encode_boost(&every).unwrap()).unwrap().domain,
        "*"
    );
}

#[test]
fn a_google_font_round_trips_by_name() {
    let mut web = boost();
    web.font = Some("Playfair Display".into());
    assert_eq!(
        decode_boost(&encode_boost(&web).unwrap()).unwrap().font,
        Some("Playfair Display".into())
    );
}

#[test]
fn non_object_json_is_refused() {
    for data in [Value::Null, json!([]), json!(5), json!("x")] {
        assert!(decode_boost(&code_for(&data)).is_err());
    }
}

#[test]
fn limits_are_inclusive() {
    let zaps: Vec<String> = (0..100).map(|n| format!(".z{n}")).collect();
    let edge = shared(json!({
        "name": "x".repeat(100), "css": "a".repeat(50_000), "zaps": zaps,
        "colors": { "hue": 360, "saturation": 0.6, "offset": -360, "invert": true,
            "originalSaturation": 0.5, "contrast": 0.4, "brightness": 1, "appearance": "dark" },
    }));
    assert!(decode_boost(&code_for(&edge)).is_ok());
}

#[test]
fn css_that_loads_from_the_web_and_selectors_that_escape_their_rule_are_refused() {
    for css in [
        "@import 'https://evil.test/x.css';",
        "a{background:url(https://evil.test/x.png)}",
        "a{background:URL( http://x )}",
        "a{background:u\\72l(https://evil.test/a)}",
        "@\\69mport 'x';",
        "a{background:image-set(\"https://evil.test/a\" 1x)}",
        "a{background:image(\"https://evil.test/a\")}",
    ] {
        assert!(
            refused(&shared(json!({ "css": css }))).contains("web"),
            "{css}"
        );
    }
    assert!(
        decode_boost(&code_for(&shared(
            json!({ "css": "a{background:url(data:image/png;base64,AAAA)}" })
        )))
        .is_ok()
    );
    for zap in [".a{}body{display:none}", ".a;b", "@media x", ".a/*", ".a\\"] {
        assert!(
            refused(&shared(json!({ "zaps": [zap] }))).contains("hidden elements"),
            "{zap}"
        );
    }
}

#[test]
fn a_selector_the_picker_escaped_is_accepted() {
    assert!(decode_boost(&code_for(&shared(json!({ "zaps": [".post\\:card"] })))).is_ok());
}

#[test]
fn a_boost_the_decoder_would_refuse_is_not_shared() {
    let mut fetching = boost();
    fetching.css = "a{background:url(https://example.com/bg.png)}".into();
    assert_eq!(encode_boost(&fetching), None);
    let mut long_name = boost();
    long_name.name = "x".repeat(101);
    assert_eq!(encode_boost(&long_name), None);
}

#[test]
fn a_shared_boost_comes_back_enabled_with_no_id_or_script() {
    let decoded = decode_boost(&encode_boost(&boost()).unwrap()).unwrap();
    assert!(decoded.enabled);
    assert_eq!(decoded.id, "");
    assert_eq!(decoded.js, "");
    assert_eq!(decoded.modified, 0.0);
}
