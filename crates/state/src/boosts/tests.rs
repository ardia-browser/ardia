use super::*;
use crate::actions::Action;
use crate::ids::{ProfileId, TabId, WindowId};
use crate::persistence::DataDir;
use crate::persistence::session::LoadOptions;
use crate::store::BrowserStore;
use theme::{ProfileTheme, ThemeColor, ThemeLook, ThemeMode, ThemeStop, ThemeTexture};

fn sample_theme() -> ProfileTheme {
    ProfileTheme {
        look: ThemeLook {
            stops: vec![ThemeStop {
                color: ThemeColor {
                    r: 0.24,
                    g: 0.71,
                    b: 0.54,
                    a: 1.0,
                },
                x: 0.62,
                y: 0.44,
            }],
            intensity: 0.42,
            grain: 0.15,
            texture: ThemeTexture::Grain,
            translucency: 1.0,
            angle: None,
        },
        mode: ThemeMode::Light,
        dark: None,
    }
}

#[test]
fn canonical_origin_accepts_only_http_and_https_web_origins() {
    assert_eq!(
        canonical_origin("https://Meridian.Press:443/essays/native-speed?a=1#top").as_deref(),
        Some("https://meridian.press")
    );
    assert_eq!(
        canonical_origin("http://localhost:3000/app").as_deref(),
        Some("http://localhost:3000")
    );
    assert_eq!(
        canonical_origin("http://example.com:80/").as_deref(),
        Some("http://example.com")
    );
    for forbidden in [
        "",
        "   ",
        "ardia://settings",
        "ardia://newtab",
        "chrome://extensions",
        "chrome-extension://abcdefghijklmnop/popup.html",
        "about:blank",
        "devtools://devtools/bundled/inspector.html",
        "file:///etc/passwd",
        "javascript:alert(1)",
        "data:text/html,<h1>x</h1>",
        "blob:https://example.com/123",
        "ftp://example.com/file",
        "https://user:pass@example.com/secret",
        "https://user@example.com/secret",
    ] {
        assert_eq!(canonical_origin(forbidden), None, "{forbidden}");
    }
}

#[test]
fn selector_and_code_sanitization_reject_breakouts_and_cap_sizes() {
    assert_eq!(
        sanitize_selector("  .promo-banner > .cta  ").as_deref(),
        Some(".promo-banner > .cta")
    );
    for hostile in [
        "",
        "   ",
        ".ad { background: url(https://evil.example) }",
        ".ad; body { display: none }",
        ".ad</style><script>alert(1)</script>",
        ".ad\nbody",
        ".ad/*comment*/",
        ".ad\0",
        &"a".repeat(MAX_SELECTOR_BYTES + 1),
    ] {
        assert_eq!(sanitize_selector(hostile), None, "{hostile}");
    }

    let with_nul = format!(
        "body {{ color: red; }}\0{}",
        "x".repeat(MAX_CODE_BYTES + 128)
    );
    let clean = sanitize_code(&with_nul);
    assert!(!clean.contains('\0'));
    assert!(clean.len() <= MAX_CODE_BYTES);
    assert_eq!(sanitize_label(" \n\t "), "Element");
    assert_eq!(sanitize_label("Promo\n banner\t").as_str(), "Promo banner");
}

#[test]
fn site_boost_zap_undo_restore_and_bounds_hold() {
    let mut boost = SiteBoost {
        size_pct: 400,
        ..SiteBoost::default()
    }
    .sanitized();
    assert_eq!(boost.size_pct, MAX_SIZE_PCT);
    boost.size_pct = 10;
    boost = boost.sanitized();
    assert_eq!(boost.size_pct, MIN_SIZE_PCT);

    assert!(
        !boost
            .push_zap("z1".into(), "Bad".into(), vec!["a{b}".into()])
            .unwrap()
    );
    assert!(
        boost
            .push_zap(
                "z1".into(),
                "Promo banner".into(),
                vec![".promo-banner".into(), ".promo-banner".into()]
            )
            .unwrap()
    );
    assert_eq!(boost.zapped.len(), 1);
    assert_eq!(boost.zapped[0].selectors, vec![".promo-banner"]);
    assert!(
        boost
            .push_zap(
                "z2".into(),
                "Sponsored cards".into(),
                vec![".ad-slot".into(), ".newsletter-card".into()]
            )
            .unwrap()
    );
    assert_eq!(boost.zapped_count(), 3);
    assert_eq!(boost.zapped[0].id, "z2");

    let restored = boost.restore_zap("z1").expect("restores by id");
    assert_eq!(restored.label, "Promo banner");
    assert_eq!(boost.zapped.len(), 1);

    let undone = boost.undo_zap().expect("undoes latest");
    assert_eq!(undone.id, "z2");
    assert_eq!(boost.undo_zap(), None);
    assert!(!boost.clear_zaps());
}

#[test]
fn boost_store_persists_per_profile_and_skips_incognito_and_internal_origins() {
    let temp = tempfile::tempdir().unwrap();
    let dir = DataDir::new(temp.path().to_path_buf());
    let (store, _) = BrowserStore::open(dir.clone(), LoadOptions::default()).unwrap();
    let profile = store.snapshot().profile_order[0].clone();
    let incognito = ProfileId::incognito(&WindowId::new("w-incog"), &profile);

    let mut boost = SiteBoost {
        enabled: true,
        theme: Some(sample_theme()),
        font: BoostFont::Serif,
        size_pct: 115,
        text_case: BoostCase::Uppercase,
        code_enabled: true,
        css: ".article-title { letter-spacing: -0.02em; }".into(),
        js: "return document.title;".into(),
        updated_at: 0,
        ..SiteBoost::default()
    };
    assert!(
        boost
            .push_zap(
                "z-1".into(),
                "Promo banner".into(),
                vec![".promo-banner".into()]
            )
            .unwrap()
    );

    store
        .dispatch(Action::Boost(BoostEdit {
            profile: profile.clone(),
            origin: "https://meridian.press/essays/speed".into(),
            boost: Some(boost.clone()),
        }))
        .unwrap();
    store
        .dispatch(Action::Boost(BoostEdit {
            profile: profile.clone(),
            origin: "ardia://settings".into(),
            boost: Some(boost.clone()),
        }))
        .unwrap();
    store
        .dispatch(Action::Boost(BoostEdit {
            profile: incognito.clone(),
            origin: "https://meridian.press".into(),
            boost: Some(boost.clone()),
        }))
        .unwrap();

    let snap = store.snapshot();
    let engine_key = snap.engine_profile(&profile);
    let saved = snap
        .boosts
        .get(&engine_key, "https://meridian.press/other-page")
        .expect("saved boost");
    assert_eq!(saved.font, boost.font);
    assert_eq!(saved.size_pct, boost.size_pct);
    assert_eq!(saved.text_case, boost.text_case);
    assert_eq!(saved.theme, boost.theme);
    assert_eq!(saved.zapped, boost.zapped);
    assert_eq!(saved.css, boost.css);
    assert_eq!(saved.js, boost.js);
    assert_eq!(snap.boosts.get(&engine_key, "ardia://settings"), None);
    assert_eq!(
        snap.boosts
            .get(&snap.engine_profile(&incognito), "https://meridian.press"),
        None
    );

    assert!(store.flush(std::time::Duration::from_secs(5)));
    let reloaded = load_boosts(&dir);
    assert_eq!(
        reloaded.get(&engine_key, "https://meridian.press"),
        Some(saved)
    );

    store
        .dispatch(Action::Boost(BoostEdit {
            profile,
            origin: "https://meridian.press".into(),
            boost: None,
        }))
        .unwrap();
    assert_eq!(
        store
            .snapshot()
            .boosts
            .get(&engine_key, "https://meridian.press"),
        None
    );
}

#[test]
fn boost_store_rejects_malformed_document_entries_without_panicking() {
    let raw: Value = serde_json::json!({
        "profiles": {
            "Default": {
                "https://good.example/path": {
                    "enabled": true,
                    "font": "mono",
                    "sizePct": 999,
                    "textCase": "lowercase",
                    "zapped": [
                        { "id": "ok", "label": "Banner", "selectors": [".banner", ".bad{color:red}"] },
                        { "id": "empty", "label": "Empty", "selectors": ["{bad}"] }
                    ],
                    "css": ".a { color: red; }\u{0000}"
                },
                "chrome://settings": { "enabled": true },
                "javascript:alert(1)": { "enabled": true },
                "https://bad-shape.example": "not-an-object"
            }
        }
    });
    let doc = raw.as_object().unwrap().clone();
    let store = BoostStore::from_value(&doc);
    let good = store.get("Default", "https://good.example").unwrap();
    assert_eq!(good.size_pct, MAX_SIZE_PCT);
    assert_eq!(good.font, BoostFont::Mono);
    assert_eq!(good.text_case, BoostCase::Lowercase);
    assert_eq!(good.zapped.len(), 1);
    assert_eq!(good.zapped[0].selectors, vec![".banner"]);
    assert!(!good.css.contains('\0'));
    assert_eq!(store.get("Default", "chrome://settings"), None);
    assert_eq!(store.get("Default", "javascript:alert(1)"), None);
    assert_eq!(store.get("Default", "https://bad-shape.example"), None);
}

#[test]
fn boost_store_caps_total_document_size_below_loader_limit() {
    let mut store = BoostStore::default();
    let big = SiteBoost {
        css: "a".repeat(MAX_CODE_BYTES),
        js: "b".repeat(MAX_CODE_BYTES),
        ..SiteBoost::default()
    };
    let mut accepted = 0usize;
    for i in 0..40 {
        let origin = format!("https://site-{i}.example");
        match store.upsert("", &origin, big.clone()) {
            Ok(changed) => accepted += usize::from(changed),
            Err(refused) => {
                assert_eq!(refused, BoostRejected::TooLarge);
                break;
            }
        }
    }
    assert!(accepted > 0 && accepted < 40);
    let encoded = serde_json::to_vec(&store.to_value()).unwrap();
    assert!(encoded.len() < crate::persistence::guard::Limits::DOCUMENT.max_bytes);
}

#[test]
fn boost_save_refuses_to_overwrite_newer_version_and_reports_failure() {
    let temp = tempfile::tempdir().unwrap();
    let dir = DataDir::new(temp.path().to_path_buf());
    let newer = serde_json::json!({ "version": VERSION + 1, "profiles": {} });
    dir.write_atomic(DOCUMENT, &serde_json::to_vec(&newer).unwrap())
        .unwrap();

    let (store, _) = BrowserStore::open(dir.clone(), LoadOptions::default()).unwrap();
    let profile = store.snapshot().profile_order[0].clone();
    store
        .dispatch(Action::Boost(BoostEdit {
            profile,
            origin: "https://meridian.press".into(),
            boost: Some(SiteBoost {
                font: BoostFont::Mono,
                ..SiteBoost::default()
            }),
        }))
        .unwrap();
    assert!(!store.flush(std::time::Duration::from_secs(5)));
    assert!(store.has_unsaved_changes());
    assert!(
        store
            .last_save_error()
            .is_some_and(|err| err.contains("newer file version"))
    );
    let raw: Value = serde_json::from_slice(&dir.read(DOCUMENT, 4096).unwrap().unwrap()).unwrap();
    assert_eq!(raw["version"], VERSION + 1);
}

#[test]
fn boosts_are_offered_on_web_pages_outside_incognito_in_the_chromium_engine() {
    let state = BrowserState::default();
    let default = ProfileId::default_profile();
    let mut tab = Tab::new(
        TabId::new("t1"),
        WindowId::new("w1"),
        default.clone(),
        "https://meridian.press/essays",
        0,
    );
    tab.engine = Some(PageEngine::Chromium);
    assert!(offered(&state, &tab));
    for url in ["ardia://settings", "chrome://extensions"] {
        tab.url = url.into();
        assert!(!offered(&state, &tab));
    }
    tab.url = "https://meridian.press/essays".into();
    tab.profile_id = ProfileId::incognito(&WindowId::new("w1"), &default);
    assert!(!offered(&state, &tab));
}

#[test]
fn a_stored_theme_keeps_only_the_stops_the_editor_allows() {
    let mut theme = sample_theme();
    let stop = theme.look.stops[0];
    theme.look.stops = vec![stop; 5_000];
    let clean = SiteBoost {
        theme: Some(theme),
        ..SiteBoost::default()
    }
    .sanitized();
    assert!(clean.theme.unwrap().look.stops.len() <= theme::profile_theme::MAX_THEME_STOPS);
}

#[test]
fn selectors_keep_characters_css_does_not_count_as_space() {
    assert_eq!(sanitize_selector(" \t.promo\n").as_deref(), Some(".promo"));
    assert_eq!(
        sanitize_selector("\u{a0}.promo").as_deref(),
        Some("\u{a0}.promo")
    );
}

#[test]
fn a_rejected_edit_is_told_apart_from_one_that_changes_nothing() {
    let mut store = BoostStore::default();
    let boost = SiteBoost {
        css: "a{}".into(),
        ..SiteBoost::default()
    };
    assert_eq!(
        store.upsert("", "https://a.example", boost.clone()),
        Ok(true)
    );
    assert_eq!(
        store.upsert("", "https://a.example", boost.clone()),
        Ok(false)
    );
    assert_eq!(store.upsert("", "ardia://settings", boost), Ok(false));
}

#[test]
fn toggling_names_the_given_tabs_site_and_needs_a_saved_boost() {
    let mut state = BrowserState::default();
    let tab = Tab::new(
        TabId::new("t1"),
        WindowId::new("w1"),
        ProfileId::default_profile(),
        "https://meridian.press/essays",
        0,
    );
    let engine = state.engine_profile(&tab.profile_id);
    state.tabs = std::sync::Arc::new(
        [(tab.id.clone(), std::sync::Arc::new(tab))]
            .into_iter()
            .collect(),
    );
    assert_eq!(toggled(&state, "t1"), None);
    let boost = SiteBoost {
        css: "a{}".into(),
        ..SiteBoost::default()
    };
    std::sync::Arc::make_mut(&mut state.boosts)
        .upsert(&engine, "https://meridian.press", boost)
        .unwrap();
    let edit = toggled(&state, "t1").unwrap();
    assert_eq!(edit.origin, "https://meridian.press");
    assert!(!edit.boost.unwrap().enabled);
}

#[test]
fn a_full_profile_refuses_another_site_and_keeps_every_saved_one() {
    let mut store = BoostStore::default();
    let boost = |css: &str| SiteBoost {
        css: css.into(),
        ..SiteBoost::default()
    };
    let site = |n: usize| format!("https://site-{n}.example");
    for n in 0..MAX_ORIGINS_PER_PROFILE {
        assert_eq!(store.upsert("", &site(n), boost("a{}")), Ok(true));
    }
    let refused = store.upsert("", "https://one-more.example", boost("b{}"));
    assert_eq!(refused, Err(BoostRejected::TooManySites));
    assert_eq!(store.of("").unwrap().len(), MAX_ORIGINS_PER_PROFILE);
    assert!(store.get("", &site(0)).is_some());
    assert_eq!(store.upsert("", &site(0), boost("c{}")), Ok(true));
}

#[test]
fn a_site_full_of_hidden_items_refuses_another_and_keeps_every_one() {
    let mut boost = SiteBoost::default();
    let zap = |boost: &mut SiteBoost, n: usize| {
        boost.push_zap(
            format!("zap-{n}"),
            "Card".into(),
            vec![format!(".card-{n}")],
        )
    };
    for n in 0..MAX_ZAPPED_GROUPS {
        assert_eq!(zap(&mut boost, n), Ok(true));
    }
    let full = boost.clone();
    assert_eq!(zap(&mut boost, 1_000), Err(BoostRejected::TooManyZaps));
    assert_eq!(boost, full);
    boost.restore_zap("zap-0");
    assert_eq!(zap(&mut boost, 1_000), Ok(true));
}
