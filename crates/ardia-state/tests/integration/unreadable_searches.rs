use crate::common::World;
use ardia_state::persistence::session::{LoadOptions, session_from_doc};
use ardia_state::settings::{Settings, SettingsMeta, SettingsPatch};
use ardia_state::state::BrowserState;
use serde_json::{Value, json};

const LISTS: [&str; 2] = ["customSearchEngines", "customSiteSearches"];

fn entry(name: &str) -> Value {
    json!({
        "id": name,
        "name": name,
        "keyword": name,
        "url": format!("https://{name}.example/?q=%s"),
    })
}

fn unreadable() -> Vec<Value> {
    let mut wrong_type = entry("typed");
    wrong_type["keyword"] = json!(7);
    let mut broken_rule = entry("script");
    broken_rule["url"] = json!("javascript:alert(%s)");
    vec![
        json!({ "id": "partial", "name": "Partial", "later": { "kept": [1, 2.5] } }),
        wrong_type,
        broken_rule,
        json!("text"),
        Value::Null,
    ]
}

fn shown(settings: &Settings, key: &str) -> Vec<String> {
    settings
        .get(key)
        .as_ref()
        .and_then(Value::as_array)
        .expect("a list")
        .iter()
        .map(|row| row["id"].as_str().expect("an id").to_owned())
        .collect()
}

fn relaunched(state: &BrowserState) -> BrowserState {
    let Ok(Value::Object(doc)) = serde_json::from_str(&state.session_json()) else {
        panic!("the session is an object");
    };
    let (session, _) = session_from_doc(doc, LoadOptions::default());
    BrowserState::from_session(session, 0)
}

fn opened_with(key: &str, rows: &[Value]) -> BrowserState {
    let mut world = World::new();
    world.open();
    let Value::Object(mut doc) = world.state.to_session_value() else {
        panic!("the session is an object");
    };
    doc["settings"][key] = json!(rows);
    let (session, _) = session_from_doc(doc, LoadOptions::default());
    BrowserState::from_session(session, world.now)
}

#[test]
fn one_unreadable_entry_hides_only_itself_and_stays_in_the_saved_session() {
    for key in LISTS {
        for bad in unreadable() {
            for at in 0..=2 {
                let mut rows = vec![entry("docs"), entry("wiki")];
                rows.insert(at, bad.clone());
                let mut state = opened_with(key, &rows);
                for _ in 0..3 {
                    assert_eq!(shown(&state.settings, key), ["docs", "wiki"], "{key} {bad}");
                    let saved = state.to_session_value()["settings"][key].clone();
                    assert_eq!(saved, json!([entry("docs"), entry("wiki"), bad]), "{key}");
                    state = relaunched(&state);
                }
            }
        }
    }
}

#[test]
fn changing_a_list_keeps_every_unreadable_entry() {
    for key in LISTS {
        let rows = [vec![entry("docs")], unreadable()].concat();
        let mut settings = Settings::from_value(Some(&json!({ key: rows })));
        for list in [
            vec![entry("docs"), entry("news")],
            vec![entry("news")],
            vec![],
        ] {
            let patch = SettingsPatch::new().set(key, &list);
            settings.apply(&mut SettingsMeta::default(), &patch, false, false);
            assert_eq!(settings.get(key), Some(json!(list)), "{key}");
            assert_eq!(settings.to_fields()[key], json!(list), "{key}");
            let saved = settings.to_value();
            assert_eq!(saved[key], json!([list, unreadable()].concat()), "{key}");
            assert_eq!(Settings::from_value(Some(&saved)), settings, "{key}");
        }
    }
}

#[test]
fn an_entry_saved_later_wins_over_a_kept_one_with_the_same_shortcut() {
    let mut kept = entry("docs");
    kept["url"] = json!("javascript:alert(%s)");
    let key = "customSiteSearches";
    let mut settings = Settings::from_value(Some(&json!({ key: [kept.clone()] })));
    assert!(settings.custom_site_searches.is_empty());
    settings.set(key, &json!([entry("docs")])).expect("a list");
    let saved = settings.to_value();
    assert_eq!(saved[key], json!([entry("docs"), kept]));
    let again = Settings::from_value(Some(&saved));
    assert_eq!(shown(&again, key), ["docs"]);
}

#[test]
fn site_searches_hidden_by_an_engine_a_twin_or_the_limit_stay_saved() {
    let mut rows: Vec<Value> = (0..102).map(|i| entry(&format!("site{i}"))).collect();
    rows.insert(1, entry("site0"));
    rows.insert(2, entry("docs"));
    let raw = json!({
        "customSearchEngines": [entry("docs")],
        "customSiteSearches": rows,
    });
    let settings = Settings::from_value(Some(&raw));
    let ids = shown(&settings, "customSiteSearches");
    assert!(!ids.contains(&"docs".to_owned()));
    let mut saved = settings.to_value()["customSiteSearches"]
        .as_array()
        .expect("a list")
        .iter()
        .map(Value::to_string)
        .collect::<Vec<_>>();
    let mut stored: Vec<String> = rows.iter().map(Value::to_string).collect();
    saved.sort_unstable();
    stored.sort_unstable();
    assert_eq!(saved, stored);
}
