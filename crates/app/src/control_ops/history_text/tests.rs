use std::sync::Arc;
use std::time::{Duration, Instant};

use engine::{BrowserEngine, MockBrowserEngine};
use state::ids::IdGen;

use super::*;
use crate::control_ops::table;

struct Fixture {
    app: Arc<AppCoordinator>,
    _dir: tempfile::TempDir,
    _scope: crate::control_scope::Entered,
}

fn fixture(on: bool) -> Fixture {
    let scope = crate::control_scope::ControlScope::isolated();
    let dir = tempfile::tempdir().unwrap();
    let engine: Arc<dyn BrowserEngine> = Arc::new(MockBrowserEngine::started());
    let app = AppCoordinator::new(
        Arc::new(crate::test_fixtures::fresh_store(IdGen::with_launch(
            "history-text",
        ))),
        engine,
        crate::CoordinatorConfig {
            data_dir: Some(dir.path().to_path_buf()),
            scratch: true,
            ..Default::default()
        },
    );
    let fixture = Fixture {
        app,
        _dir: dir,
        _scope: scope,
    };
    change(&fixture.app, vec![("historyFullTextEnabled", on.into())]);
    fixture.sync();
    fixture
}

impl Fixture {
    fn sync(&self) {
        let settings = self.app.store().snapshot().settings.clone();
        self.app.sync_history_index_settings(&settings);
    }

    fn call(&self, name: &str, params: Value) -> Result<Value, ControlError> {
        let method = table::find(name).expect("a listed method");
        method.checked(&params)?;
        match &method.run {
            table::Run::Now(run) => run(&self.app, 0, &params),
            table::Run::Later(run) => {
                let (tx, rx) = std::sync::mpsc::sync_channel(1);
                run(
                    &self.app,
                    0,
                    params,
                    Box::new(move |answer| {
                        let _ = tx.send(answer);
                    }),
                );
                let deadline = Instant::now() + Duration::from_secs(20);
                loop {
                    self.app.poll_parked();
                    self.app.pump();
                    if let Ok(answer) = rx.recv_timeout(Duration::from_millis(5)) {
                        return answer;
                    }
                    assert!(Instant::now() < deadline, "{name} never answered");
                }
            }
        }
    }

    fn store(&self, profile: &str, url: &str, source: Option<&str>, text: &str) {
        let (to, stored) = std::sync::mpsc::sync_channel(1);
        let doc = storage::full_text::OwnedIndexDocument {
            profile: profile.to_owned(),
            url: url.to_owned(),
            source: source.map(str::to_owned),
            title: "Title".to_owned(),
            text: browsing::history_index::PageText::plain(text),
            visited_ms: state::store::now_ms(),
            keep_earlier: false,
        };
        self.app.index_for_tests(doc, to);
        assert!(stored.recv_timeout(Duration::from_secs(20)).unwrap());
    }

    fn urls(&self, params: Value) -> Vec<String> {
        let found = self.call(SEARCH, params).unwrap();
        found["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|item| item["url"].as_str().unwrap().to_owned())
            .collect()
    }
}

const POST: &str = "https://x.com/jane/status/123";

#[test]
fn everything_but_status_is_refused_while_off_and_says_how_to_turn_it_on() {
    let f = fixture(false);
    for (name, params) in [
        ("history.text.search", json!({ "query": "a" })),
        (
            "history.text.rules",
            json!({ "list": "block", "add": ["a.example"] }),
        ),
        ("history.text.keep", json!({ "days": 7 })),
        ("history.text.delete", json!({ "all": true })),
    ] {
        let error = f.call(name, params).unwrap_err();
        assert_eq!((error.code, error.message.as_str()), ("refused", OFF));
    }
    let status = f.call("history.text.status", json!({})).unwrap();
    assert_eq!(status["state"], "off");
    assert_eq!(status["pages"], Value::Null);
}

#[test]
fn a_search_names_the_exact_post_and_where_it_was_seen() {
    let f = fixture(true);
    f.store(
        "",
        POST,
        Some("https://x.com/home"),
        "quantum chips are here",
    );
    let found = f
        .call(SEARCH, json!({ "query": "quantum chips", "limit": 5 }))
        .unwrap();
    let item = &found["items"][0];
    assert_eq!(item["url"], POST);
    assert_eq!(item["kind"], "post");
    assert_eq!(item["sourceUrl"], "https://x.com/home");
    assert_eq!(item["snippet"], "quantum chips are here");
    assert_eq!(item["matched"], json!(["quantum", "chips"]));
    for query in ["\"", "* OR (", "NEAR(", "'; --"] {
        assert!(f.call(SEARCH, json!({ "query": query })).is_ok(), "{query}");
    }
}

#[test]
fn another_profile_is_searched_only_by_name_and_private_ones_never() {
    let f = fixture(true);
    let made = f.app.dispatch_action(Action::CreateProfile {
        name: "Work".into(),
        color: None,
        icon: None,
    });
    let work = made.unwrap().profile.unwrap();
    let engine_profile = f.app.store().snapshot().engine_profile(&work);
    f.store("", "https://home.example/", None, "quantum");
    f.store(&engine_profile, "https://work.example/", None, "quantum");
    assert_eq!(
        f.urls(json!({ "query": "quantum" })),
        ["https://home.example/"]
    );
    assert_eq!(
        f.urls(json!({ "query": "quantum", "profile": work.as_str() })),
        ["https://work.example/"]
    );
    let private = ProfileId::incognito(&state::WindowId::new("w"), &work);
    for unknown in [private.as_str(), "nobody"] {
        let refused = f.call(SEARCH, json!({ "query": "quantum", "profile": unknown }));
        assert_eq!(refused.unwrap_err().code, "no_window", "{unknown}");
    }
}

#[test]
fn rules_and_retention_are_checked_and_hide_what_no_longer_fits() {
    let f = fixture(true);
    f.store("", "https://bank.example/a", None, "quantum");
    f.store("", POST, None, "quantum");
    let rules = |params| f.call("history.text.rules", params);
    let added = rules(json!({ "list": "block", "add": [" bank.example "] })).unwrap();
    assert_eq!(added["block"], json!(["bank.example"]));
    f.sync();
    assert_eq!(f.urls(json!({ "query": "quantum" })), [POST]);
    let bad = rules(json!({ "list": "allow", "add": ["regex:("] })).unwrap_err();
    assert!(bad.message.contains("unclosed group"), "{}", bad.message);
    assert!(rules(json!({ "list": "allow", "remove": ["nope.example"] })).is_err());
    assert!(rules(json!({ "list": "allow" })).is_err());
    assert!(rules(json!({ "add": ["a.example"] })).is_err());
    rules(json!({ "list": "allow", "add": ["x.com"] })).unwrap();
    let missing = rules(json!({ "remove": ["bank.example", "nope.example"] })).unwrap_err();
    assert!(missing.message.contains("nope.example"));
    assert!(rules(json!({ "list": "allow", "remove": ["bank.example"] })).is_err());
    let status = f.call("history.text.status", json!({})).unwrap();
    assert_eq!(status["block"], json!(["bank.example"]), "nothing changed");
    let removed = rules(json!({ "remove": ["glob:bank.example", " x.com"] })).unwrap();
    assert_eq!(removed, json!({ "allow": [], "block": [] }));
    for (days, taken) in [(0, true), (45, true), (3650, true), (3651, false)] {
        let kept = f.call("history.text.keep", json!({ "days": days }));
        assert_eq!(kept.is_ok(), taken, "{days}");
    }
    let status = f.call("history.text.status", json!({})).unwrap();
    assert_eq!(status["state"], "ready");
    assert_eq!(status["keepDays"], 3650);
}

#[test]
fn long_addresses_never_outgrow_the_reply() {
    let f = fixture(true);
    for n in 0..70 {
        let page = format!("https://a.example/{n}/{}", "x".repeat(12 * 1024));
        f.store("", &page, None, "quantum");
    }
    let found = f
        .call(
            "history.text.search",
            json!({ "query": "quantum", "limit": 100 }),
        )
        .unwrap();
    let listed = found["items"].as_array().unwrap().len();
    assert!((1..70).contains(&listed), "{listed}");
    assert!(found.to_string().len() < 1024 * 1024);
}

#[test]
fn a_place_that_cannot_be_read_is_refused_instead_of_searching_everywhere() {
    let f = fixture(true);
    f.store("", POST, None, "quantum");
    for query in [
        "site:example.com:abc quantum",
        "SITE: quantum",
        "quantum url:docs.example/guide",
    ] {
        let refused = f.call("history.text.search", json!({ "query": query }));
        assert_eq!(refused.unwrap_err().code, "bad_request", "{query}");
    }
    assert_eq!(f.urls(json!({ "query": "site:x.com quantum" })), [POST]);
}

#[test]
fn deleting_takes_exactly_one_target_and_counts_what_went() {
    let f = fixture(true);
    for page in ["https://a.example/1", "https://sub.a.example/2", POST] {
        f.store("", page, None, "quantum");
    }
    let delete = |params| f.call("history.text.delete", params);
    for unclear in [
        json!({}),
        json!({ "all": false }),
        json!({ "all": true, "site": "a.example" }),
        json!({ "site": "not a site" }),
    ] {
        assert_eq!(delete(unclear).unwrap_err().code, "bad_request");
    }
    assert_eq!(
        delete(json!({ "site": "a.example" })).unwrap()["deleted"],
        2
    );
    let later = state::store::now_ms() + 60_000;
    assert_eq!(delete(json!({ "since": later })).unwrap()["deleted"], 0);
    assert_eq!(delete(json!({ "all": true })).unwrap()["deleted"], 1);
    assert_eq!(f.urls(json!({ "query": "quantum" })), [""; 0]);
}

#[test]
fn page_text_answers_the_socket_and_never_a_plugin() {
    for method in METHODS {
        assert!(crate::control_ops::debug::socket_only(method.name));
        assert!(table::listed().any(|listed| listed.name == method.name));
    }
    for older in ["history.search", "history.remove", "history.clear"] {
        assert!(table::find(older).is_some());
        assert!(!crate::control_ops::debug::socket_only(older));
    }
}
