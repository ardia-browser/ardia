use ardia_state::boosts::{
    Boost, BoostCase, boost_domain, boostable_domain, host_matches, importable_css, safe_selector,
    valid_boost, valid_colors,
};
use serde_json::{Value, json};

fn good() -> Value {
    json!({
        "name": "n", "author": "", "domain": "a.com", "subdomains": false, "enabled": true,
        "colors": null, "font": null, "size": 100, "textCase": "none", "zaps": [],
        "css": "", "js": "", "modified": 1
    })
}

fn with(patch: Value) -> Value {
    let mut base = good();
    for (key, value) in patch.as_object().unwrap() {
        base[key] = value.clone();
    }
    base
}

fn boost(domain: &str, subdomains: bool) -> Boost {
    let mut boost = Boost::blank("b".into(), domain, 0.0);
    boost.subdomains = subdomains;
    boost
}

#[test]
fn a_malformed_boost_is_rejected() {
    assert!(valid_boost("x", &good()).is_some());
    assert!(valid_boost("x", &with(json!({ "size": 99 }))).is_none());
    assert!(valid_boost("x", &with(json!({ "domain": " " }))).is_none());
    for domain in ["com", "co.uk", "www.com", "uk"] {
        assert!(
            valid_boost("x", &with(json!({ "domain": domain }))).is_none(),
            "{domain}"
        );
    }
    for domain in ["example.com/path", "a b.com", "exa_mple.com:80"] {
        assert!(
            valid_boost("x", &with(json!({ "domain": domain }))).is_none(),
            "{domain}"
        );
    }
    assert!(valid_boost("x", &with(json!({ "domain": "localhost" }))).is_some());
    assert!(valid_boost("x", &with(json!({ "domain": "*" }))).is_some());
    for domain in ["*.com", "**", "a*.com"] {
        assert!(
            valid_boost("x", &with(json!({ "domain": domain }))).is_none(),
            "{domain}"
        );
    }
    assert!(valid_boost("x", &with(json!({ "domain": "example.co.uk" }))).is_some());
    assert!(valid_boost("x", &with(json!({ "zaps": [1] }))).is_none());
    assert!(valid_boost("x", &with(json!({ "colors": { "hue": 1 } }))).is_none());
}

#[test]
fn missing_and_mistyped_fields_are_rejected() {
    for key in [
        "name",
        "author",
        "domain",
        "subdomains",
        "enabled",
        "colors",
        "font",
        "size",
        "textCase",
        "zaps",
        "css",
        "js",
        "modified",
    ] {
        let mut raw = good();
        raw.as_object_mut().unwrap().remove(key);
        assert!(valid_boost("x", &raw).is_none(), "{key}");
    }
    assert!(valid_boost("x", &with(json!({ "font": 5 }))).is_none());
    assert!(valid_boost("x", &with(json!({ "textCase": "shout" }))).is_none());
    assert!(valid_boost("x", &with(json!({ "modified": "1" }))).is_none());
    assert!(valid_boost("x", &json!([])).is_none());
    assert!(valid_boost("x", &Value::Null).is_none());
}

#[test]
fn a_boost_past_the_engine_limits_is_dropped() {
    assert!(valid_boost("x", &good()).is_some());
    assert!(valid_boost(&"x".repeat(129), &good()).is_none());
    assert!(valid_boost("x", &with(json!({ "css": "a".repeat(1024 * 1024 + 1) }))).is_none());
    assert!(valid_boost("x", &with(json!({ "js": "a".repeat(1024 * 1024 + 1) }))).is_none());
    assert!(valid_boost("x", &with(json!({ "css": "a".repeat(1024 * 1024) }))).is_some());
    let astral = "\u{1f600}".repeat(524_289);
    assert!(valid_boost("x", &with(json!({ "css": astral }))).is_none());
}

#[test]
fn colours_are_normalised_on_the_way_in() {
    let raw = json!({
        "hue": -30, "saturation": 4, "offset": 500, "invert": true,
        "originalSaturation": -1, "contrast": 2, "brightness": 9, "appearance": "dark"
    });
    let colors = valid_colors(&raw).unwrap();
    assert_eq!(colors.hue, 330.0);
    assert_eq!(colors.saturation, 1.0);
    assert_eq!(colors.offset, 500.0);
    assert_eq!(colors.original_saturation, 0.0);
    assert_eq!(colors.contrast, 1.0);
    assert_eq!(colors.brightness, 1.0);
    let mut bad = raw.clone();
    bad["appearance"] = json!("auto");
    assert!(valid_colors(&bad).is_none());
    bad = raw;
    bad.as_object_mut().unwrap().remove("appearance");
    assert!(valid_colors(&bad).is_none());
}

#[test]
fn a_valid_boost_writes_back_the_same_json() {
    let raw = json!({
        "id": "x", "name": "n", "author": "a", "domain": "a.com", "subdomains": true,
        "enabled": false,
        "colors": { "hue": 210, "saturation": 0.6, "offset": 30, "invert": false,
            "originalSaturation": 0.5, "contrast": 0.5, "brightness": 0, "appearance": null },
        "font": "Futura", "size": 125, "textCase": "title", "zaps": [".a"], "css": "b{}",
        "js": "1", "modified": 1795624452665i64
    });
    let boost = valid_boost("x", &raw).unwrap();
    assert_eq!(boost.text_case, BoostCase::Title);
    assert_eq!(boost.to_value().to_string(), raw.to_string());
    assert_eq!(
        boost
            .without_id()
            .as_object()
            .unwrap()
            .keys()
            .next()
            .unwrap(),
        "name"
    );
}

#[test]
fn a_boost_covers_its_domain_and_the_www_variant() {
    for host in ["example.com", "www.example.com", "WWW.Example.com."] {
        assert!(host_matches("example.com", false, host), "{host}");
    }
}

#[test]
fn other_subdomains_need_the_toggle() {
    assert!(!host_matches("example.com", false, "dashboard.example.com"));
    assert!(host_matches("example.com", true, "dashboard.example.com"));
    assert!(host_matches("example.com", true, "a.b.example.com"));
}

#[test]
fn lookalike_hosts_never_match() {
    assert!(!host_matches("example.com", true, "notexample.com"));
    assert!(!host_matches("example.com", true, "example.com.evil.test"));
    assert!(!host_matches("example.com", false, ""));
    assert!(!host_matches("", false, "example.com"));
}

#[test]
fn a_boost_made_on_www_gets_the_bare_domain() {
    assert_eq!(boost_domain("www.example.com"), "example.com");
    assert_eq!(
        boost_domain("dashboard.example.com"),
        "dashboard.example.com"
    );
}

#[test]
fn an_every_site_boost_matches_any_host_and_ignores_the_subdomains_flag() {
    for host in [
        "example.com",
        "www.example.com",
        "a.b.example.co.uk",
        "localhost",
    ] {
        assert!(host_matches("*", false, host), "{host}");
        assert!(host_matches("*", true, host), "{host}");
    }
    assert!(!host_matches("*", false, ""));
    let mut off = boost("*", false);
    off.enabled = false;
    let list = [boost("*", false), off];
    assert_eq!(
        ardia_state::boosts::boosts_for_host(&list, "other.com").len(),
        1
    );
}

#[test]
fn only_enabled_boosts_apply() {
    let mut off = boost("example.com", false);
    off.enabled = false;
    let list = [boost("example.com", false), off, boost("other.com", false)];
    let hits = ardia_state::boosts::boosts_for_host(&list, "www.example.com");
    assert_eq!(hits.len(), 1);
    assert!(hits[0].matches_host("example.com"));
}

#[test]
fn registrable_domains_only() {
    assert!(boostable_domain("Localhost"));
    assert!(boostable_domain("www.example.com"));
    assert!(boostable_domain(" example.com. "));
    assert!(!boostable_domain("127.0.0.1"));
    assert!(!boostable_domain("1.2"));
    assert!(!boostable_domain("co.uk"));
    assert!(!boostable_domain("com.au"));
    assert!(boostable_domain("a.co.uk"));
    assert!(!boostable_domain(&format!("{}.com", "a".repeat(64))));
    assert!(boostable_domain(&format!("{}.com", "a".repeat(63))));
}

#[test]
fn a_zap_that_would_break_out_of_its_rule_is_unsafe() {
    for selector in [
        ".x{}body{display:none}",
        " ",
        "",
        ".a;b",
        "@media x",
        ".a/*",
        ".a\\",
        "a<b",
        "a}",
    ] {
        assert!(!safe_selector(selector), "{selector:?}");
    }
    for selector in [".ad", "#banner", ".post\\:card", ".a\\\\"] {
        assert!(safe_selector(selector), "{selector:?}");
    }
}

#[test]
fn css_that_fetches_from_the_web_is_not_importable() {
    for css in [
        "@import 'https://evil.test/x.css';",
        "a{background:url(https://evil.test/x.png)}",
        "a{background:URL( http://x )}",
        "a{background:u\\72l(https://evil.test/a)}",
        "@\\69mport 'x';",
        "a{background:image-set(\"https://evil.test/a\" 1x)}",
        "a{background:image(\"https://evil.test/a\")}",
        "a{background:cross-fade(a, b)}",
        "a{content:src(x)}",
        "a{background:url()}",
        "a{background:url( 'data:image/png;base64,AAAA')}",
        "a{b:url(data:x) c:url(//x)}",
    ] {
        assert!(!importable_css(css), "{css}");
    }
    for css in [
        "a{background:url(data:image/png;base64,AAAA)}",
        "a{background:url('data:image/png;base64,AAAA')}",
        "a{background:url(\"DATA:image/png;base64,AAAA\")}",
        "a{background:url( data:image/png;base64,AAAA)}",
        "a{color:red}",
        "",
    ] {
        assert!(importable_css(css), "{css}");
    }
}
