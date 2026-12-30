#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};

use crate::common;
use crate::common::{difference, load};
use mobile_sync::companion::adapters::{day_of, is_web_url};
use mobile_sync::companion::legacy::from_legacy_url;
use mobile_sync::companion::logins::{escaped_bytes, fillable_origin};
use mobile_sync::companion::theme::theme_of;
use mobile_sync::companion::view::{ViewProfile, build_view, data_owner};
use serde_json::{Value, json};
use sync_merge::Clock;
use sync_merge::scope::{SyncFile, parse_sync_file};
use sync_merge::{ScopeState, SyncRecord, assign_positions, canonical, hlc_wall};

fn cases(name: &str) -> Vec<Value> {
    let pure = load("pure.json");
    let list = pure[name].as_array().unwrap().clone();
    assert!(!list.is_empty(), "{name} has cases");
    list
}

fn scope_of(records: &Value, value: impl Fn(&Value) -> Value) -> ScopeState {
    let mut state = ScopeState::default();
    for (key, record) in records.as_object().unwrap() {
        state.put_record(
            key,
            SyncRecord {
                h: "000000000.0000.x".into(),
                v: value(record),
                o: ("x".into(), 1),
            },
        );
    }
    state
}

fn phone_profile(title: &str) -> ViewProfile {
    let url = "https://example.org/";
    let app = json!({"prof:home": {}, "dev:desktop": {"n": "Desktop"}});
    let profile = json!({
        "tabs:desktop": {"tabs": [{"u": url, "t": title}]},
        "pin:t:page": {"u": url, "ti": title},
        "h:https://example.org/": {"vt": [1], "t": title}
    });
    let scopes = [
        ("app".into(), scope_of(&app, Value::clone)),
        ("p:home".into(), scope_of(&profile, Value::clone)),
    ]
    .into_iter()
    .collect();
    build_view(&scopes, "phone").profiles.remove(0)
}

fn page_titles(profile: &ViewProfile) -> [&str; 3] {
    [
        &profile.device_tabs[0].tabs[0].title,
        &profile.pinned.tiles[0].tab.title,
        &profile.history[0].title,
    ]
}

#[test]
fn phone_sync_page_titles_are_single_line_and_keep_direction_marks() {
    let reported = phone_profile("Phone\u{202e}\u{2028}tab");
    assert_eq!(page_titles(&reported), ["Phone tab"; 3]);
    let controls = ('\u{202a}'..='\u{202e}').chain('\u{2066}'..='\u{2069}');
    for control in controls {
        for separator in ['\u{2028}', '\u{2029}', '\n', '\r', '\t'] {
            let profile = phone_profile(&format!("Phone{control}{separator}tab\u{200f}שלום"));
            assert_eq!(page_titles(&profile), ["Phone tab\u{200f}שלום"; 3]);
        }
    }
}

proptest::proptest! {
    #[test]
    fn phone_sync_page_titles_stay_clean_after_caching(
        prefix in proptest::prelude::any::<String>(),
        suffix in proptest::prelude::any::<String>(),
    ) {
        let profile = phone_profile(&format!("{prefix}\u{202e}\u{2028}{suffix}"));
        let encoded = serde_json::to_vec(&profile).unwrap();
        let restored: ViewProfile = serde_json::from_slice(&encoded).unwrap();
        proptest::prop_assert_eq!(page_titles(&restored), page_titles(&profile));
        for title in page_titles(&profile) {
            let unsafe_text = title.chars().any(|c| {
                c.is_control() || matches!(c, '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
            });
            proptest::prop_assert!(!unsafe_text);
        }
    }
}

#[test]
fn phone_sync_page_titles_preserve_pin_names_and_folder_membership() {
    let records = json!({
        "pin:t:a": {"u": "https://a.test/", "t": "My\u{202e}\npage", "ti": "Original"},
        "pin:t:b": {"u": "https://b.test/", "t": "", "ti": "Other\u{2029}page"},
        "tilefold:a": {"f": "folder"},
        "tilefold:b": {"f": "folder"},
        "tilefold:n:folder": {"n": "My\u{202e}\nfolder"}
    });
    let scope = scope_of(&records, Value::clone);
    let pinned = mobile_sync::companion::pinned::pinned_area(Some(&scope));
    assert_eq!(pinned.tiles[0].tab.title, "My folder");
    let tabs = pinned.tiles[0].folder.as_ref().unwrap();
    assert_eq!(tabs[0].title, "My page");
    assert_eq!(tabs[1].title, "Other page");
    assert_eq!(scope.records["pin:t:a"].v, records["pin:t:a"]);
}

#[test]
fn phone_sync_page_titles_from_old_snapshots_are_clean() {
    let mut profile = phone_profile("Phone tab");
    let old = "Phone\u{202e}\u{2028}tab";
    profile.device_tabs[0].tabs[0].title = old.into();
    profile.pinned.tiles[0].tab.title = old.into();
    profile.history[0].title = old.into();
    let encoded = serde_json::to_vec(&profile).unwrap();
    let restored = serde_json::from_slice(&encoded).unwrap();
    assert_eq!(page_titles(&restored), ["Phone tab"; 3]);
}

#[test]
fn canonical_json_matches() {
    for case in cases("canonical") {
        assert_eq!(
            canonical(&case["value"]),
            case["canonical"].as_str().unwrap(),
            "{case}"
        );
    }
}

#[test]
fn hybrid_clock_matches() {
    let mut now = cases("hlc")[0]["now"].as_i64().unwrap();
    let time = Arc::new(AtomicI64::new(now));
    let source = Arc::clone(&time);
    let mut c = Clock::with_clock(
        "devaaaaaaaaaaaaaaaaaaaaaaa",
        None,
        Arc::new(move || source.load(Ordering::SeqCst)),
    );
    let mut first_at = true;
    for case in cases("hlc") {
        if let Some(at) = case["now"].as_i64() {
            now = at;
        }
        time.store(now, Ordering::SeqCst);
        let out = match case["op"].as_str().unwrap() {
            "tick" => c.tick(),
            "at" => {
                let offset = if first_at { -100 } else { 100 };
                first_at = false;
                c.at(now + offset)
            }
            "observe" => {
                c.observe(case["in"].as_str().unwrap());
                c.last()
            }
            other => panic!("unknown op {other}"),
        };
        assert_eq!(out, case["out"].as_str().unwrap(), "{case}");
    }
}

#[test]
fn walls_match() {
    for case in cases("walls") {
        assert_eq!(
            hlc_wall(case["h"].as_str().unwrap()),
            case["wall"].as_i64().unwrap(),
            "{case}"
        );
    }
}

#[test]
fn fractional_positions_match() {
    for case in cases("order") {
        let input: Vec<Option<&str>> = case["input"]
            .as_array()
            .unwrap()
            .iter()
            .map(Value::as_str)
            .collect();
        let out: Vec<String> = assign_positions(&input);
        let expected: Vec<String> = case["out"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap().to_owned())
            .collect();
        assert_eq!(out, expected, "{case}");
    }
}

#[test]
fn legacy_urls_match() {
    for case in cases("legacy") {
        assert_eq!(
            from_legacy_url(case["url"].as_str().unwrap()),
            case["out"].as_str().unwrap(),
            "{case}"
        );
    }
}

#[test]
fn fillable_origins_match() {
    for case in cases("origins") {
        assert_eq!(
            fillable_origin(case["origin"].as_str().unwrap()),
            case["fillable"].as_bool().unwrap(),
            "{case}"
        );
    }
}

#[test]
fn escaped_bytes_match() {
    for case in cases("escapedBytes")
        .into_iter()
        .filter(|c| !c["text"].as_str().unwrap().contains(common::LONE_SURROGATE))
    {
        assert_eq!(
            escaped_bytes(case["text"].as_str().unwrap()) as u64,
            case["bytes"].as_u64().unwrap(),
            "{case}"
        );
    }
}

#[test]
fn days_match() {
    for case in cases("days") {
        assert_eq!(
            day_of(case["at"].as_i64().unwrap()),
            case["day"].as_str().unwrap(),
            "{case}"
        );
    }
}

#[test]
fn web_urls_match() {
    for case in cases("webUrls") {
        assert_eq!(
            is_web_url(case["url"].as_str().unwrap()),
            case["web"].as_bool().unwrap(),
            "{case}"
        );
    }
}

#[test]
fn themes_match() {
    for case in cases("themes") {
        let app = scope_of(&case["records"], |r| {
            r.get("v").cloned().unwrap_or(Value::Null)
        });
        let profile = case["profileTheme"].clone();
        let theme = theme_of(&app, "p", (!profile.is_null()).then_some(&profile));
        let got = serde_json::to_value(theme).unwrap();
        if let Some(d) = difference(&got, &case["theme"], "theme") {
            panic!("{d}");
        }
    }
}

#[test]
fn data_owners_match() {
    for case in cases("owners") {
        let app = scope_of(&case["records"], Value::clone);
        for (id, owner) in case["owners"].as_object().unwrap() {
            assert_eq!(
                data_owner(Some(&app), id),
                owner.as_str().unwrap(),
                "{case}"
            );
        }
    }
}

#[test]
fn sync_file_parsing_matches() {
    for case in cases("parse") {
        let parsed = parse_sync_file(case["payload"].as_str().unwrap()).map(|file| match file {
            SyncFile::Log(log) => serde_json::to_value(log).unwrap(),
            SyncFile::Snapshot(snapshot) => serde_json::to_value(snapshot).unwrap(),
        });
        let got = parsed.unwrap_or(Value::Null);
        let mut expected = case["file"].clone();
        if let Some(fields) = expected.as_object_mut() {
            fields.retain(|k, _| {
                [
                    "v", "kind", "device", "seq", "at", "ops", "vv", "seen", "records",
                ]
                .contains(&k.as_str())
            });
        }
        if let Some(d) = difference(&got, &expected, "file") {
            panic!("{}: {d}", case["payload"]);
        }
    }
}
