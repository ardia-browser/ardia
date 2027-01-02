use std::sync::Arc;

use engine::EngineEvent;
use engine::mock::MockCall;
use parking_lot::Mutex;
use serde_json::{Value, json};
use state::TabId;
use state::actions::Action;
use state::boosts::{BoostEdit, MAX_CODE_BYTES, SiteBoost};
use ui::UiHost;
use ui::host::HostCommand;
use ui::host::boost::BoostCommand;

use crate::common::{Harness, poll_until};

const SITE: &str = "https://one.example";

#[derive(Default)]
struct FakePage {
    installed: bool,
    calls: Vec<String>,
    zaps: Vec<Value>,
}

fn boosted_page(h: &Harness) -> Arc<Mutex<FakePage>> {
    let page = Arc::new(Mutex::new(FakePage::default()));
    let seen = page.clone();
    h.engine.set_evaluator(move |_, script| {
        let mut page = seen.lock();
        if script.contains("const makeReadable") {
            page.installed = true;
        }
        let Some(at) = script.rfind("return ardiaBoosts.") else {
            return Ok(Some(json!({ "ready": true })));
        };
        if !page.installed {
            return Ok(Some(json!({ "missing": true })));
        }
        let call = script[at + "return ardiaBoosts.".len()..].to_owned();
        let reply = if call.starts_with("apply(") {
            json!({ "applied": call.contains("\"enabled\":true") })
        } else if call.starts_with("startZap(") {
            page.zaps.pop().unwrap_or(json!({ "kind": "done" }))
        } else {
            json!(true)
        };
        page.calls.push(call);
        Ok(Some(reply))
    });
    page
}

fn applied(page: &Mutex<FakePage>) -> usize {
    let calls = &page.lock().calls;
    calls
        .iter()
        .filter(|call| call.starts_with("apply(") && call.contains("\"enabled\":true"))
        .count()
}

fn save(h: &Harness, tab: &TabId, origin: &str, boost: SiteBoost) {
    h.act(Action::Boost(BoostEdit {
        profile: h.tab_profile(tab),
        origin: origin.into(),
        boost: Some(boost),
    }));
}

fn styled(css: &str) -> SiteBoost {
    SiteBoost {
        css: css.into(),
        ..SiteBoost::default()
    }
}

#[test]
fn every_new_document_gets_its_boost_without_a_word_from_the_page() {
    let h = Harness::new("boosts");
    let page = boosted_page(&h);
    let tab = h.open_active(&format!("{SITE}/story"));
    save(&h, &tab, SITE, styled("p{color:red}"));
    assert!(poll_until(|| (h.pump(), applied(&page)).1 > 0));
    for reload in 1..=2 {
        let before = {
            let mut page = page.lock();
            page.installed = false;
            page.calls.clear();
            page.calls.len()
        };
        h.engine
            .emit(EngineEvent::DocumentCommitted { tab: h.live(&tab) });
        assert!(
            poll_until(|| (h.pump(), applied(&page)).1 > before),
            "reload {reload} applies the Boost again"
        );
    }
    let apart = h.engine.calls().into_iter().all(|call| match call {
        MockCall::Evaluate(_, code) => !code.contains("ardiaBoosts"),
        MockCall::DevTools(_, method, Some(params)) if method == "Runtime.evaluate" => {
            params.get("contextId").is_some()
        }
        _ => true,
    });
    assert!(apart, "Boosts never run in the page's own world");
}

#[test]
fn a_page_without_a_boost_is_left_alone() {
    let h = Harness::new("boosts");
    let page = boosted_page(&h);
    let tab = h.open_active(&format!("{SITE}/story"));
    h.engine
        .emit(EngineEvent::DocumentCommitted { tab: h.live(&tab) });
    h.pump();
    assert!(page.lock().calls.is_empty());
    assert!(!page.lock().installed);
}

#[test]
fn a_zap_that_cannot_be_saved_comes_back_and_says_why() {
    let h = Harness::new("boosts");
    let page = boosted_page(&h);
    let tab = h.open_active(&format!("{SITE}/story"));
    let full = "a".repeat(MAX_CODE_BYTES);
    for n in 0.. {
        let boost = SiteBoost {
            js: full.clone(),
            ..styled(&full)
        };
        let edit = Action::Boost(BoostEdit {
            profile: h.tab_profile(&tab),
            origin: format!("https://filler-{n}.example"),
            boost: Some(boost),
        });
        if h.app.dispatch_action(edit).is_err() {
            break;
        }
    }
    for size in [40_000, 4_000, 400, 40] {
        for n in 0.. {
            let edit = Action::Boost(BoostEdit {
                profile: h.tab_profile(&tab),
                origin: format!("https://rest-{size}-{n}.example"),
                boost: Some(styled(&"b".repeat(size))),
            });
            if h.app.dispatch_action(edit).is_err() {
                break;
            }
        }
    }
    h.pump();
    page.lock().zaps = vec![
        json!({ "kind": "done" }),
        json!({ "kind": "zapped", "selectors": [".ad"], "label": "Ad" }),
    ];
    h.app.send(HostCommand::Boost(BoostCommand::StartZap {
        tab: tab.clone(),
        intensity: 1,
    }));
    let toast = |h: &Harness| {
        let state = h.state();
        let window = state.window(h.window().as_str()).unwrap();
        let said = window.chrome.toasts.iter();
        said.filter(|toast| toast.message.contains("room") || toast.message.contains("large"))
            .count()
    };
    assert!(
        poll_until(|| (h.pump(), toast(&h)).1 == 1),
        "the window says why"
    );
    assert!(
        poll_until(|| {
            h.pump();
            let calls = &page.lock().calls;
            calls
                .iter()
                .any(|call| call.starts_with("apply(") && call.contains("\"enabled\":false"))
        }),
        "the page is told to show the element again"
    );
    let profile = h.state().engine_profile(&h.tab_profile(&tab));
    assert!(h.state().boosts.get(&profile, SITE).is_none());
}
