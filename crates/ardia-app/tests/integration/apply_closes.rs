use ardia_state::actions::Action;
use ardia_state::settings::SettingsPatch;
use ardia_state::{GroupId, ProfileId, TabId};
use serde_json::{Value, json};

use crate::common::Harness;

fn harness(dir: &std::path::Path) -> Harness {
    let h = Harness::scratch("closes", dir);
    h.settings(SettingsPatch::new().set("cliControl", true));
    h
}

fn work(h: &Harness) -> ProfileId {
    h.act(Action::CreateProfile {
        name: "Work".into(),
        color: None,
        icon: None,
    })
    .profile
    .expect("profile")
}

fn apply(h: &Harness, ops: Value) -> Value {
    let answer = h
        .app
        .answer_control("apply", &json!({ "ops": ops }))
        .expect("apply answers");
    h.pump();
    answer
}

fn opened(h: &Harness, profile: &ProfileId, extra: Value) -> TabId {
    let mut op =
        json!({"op": "open", "urls": ["https://example.org/"], "profile": profile.as_str()});
    if let (Some(op), Some(extra)) = (op.as_object_mut(), extra.as_object()) {
        op.extend(extra.clone());
    }
    let answer = apply(h, json!([op]));
    assert_eq!(answer["ok"], true, "{answer}");
    let tab = TabId::new(answer["results"][0]["tabs"][0].as_str().expect("a tab"));
    assert_eq!(h.tab_profile(&tab), *profile);
    tab
}

fn asks_before_leaving(h: &Harness, tab: &TabId) {
    h.engine
        .set_asks_before_leaving(h.live(tab), true)
        .expect("the page asks");
}

fn leaves(h: &Harness, tab: &TabId, leave: bool) {
    assert!(
        h.engine.answer_leave_prompt(h.live(tab), leave),
        "{tab} was asked"
    );
    h.app.poll_parked();
    h.pump();
}

fn ok(answer: &Value) -> &Value {
    assert_eq!(answer["ok"], true, "{answer}");
    assert_eq!(answer["applied"], 1, "{answer}");
    &answer["results"][0]["outcomes"]
}

fn closes_after_the_page_answers(profile: impl Fn(&Harness) -> ProfileId) {
    let dir = tempfile::tempdir().expect("data dir");
    let h = harness(dir.path());
    let profile = profile(&h);
    let tab = opened(&h, &profile, json!({}));
    asks_before_leaving(&h, &tab);
    let answer = apply(&h, json!([{"op": "tab.close", "tabs": [tab.as_str()]}]));
    assert_eq!(ok(&answer)[tab.as_str()], "asking", "{answer}");
    assert!(
        h.state().tab(tab.as_str()).is_some(),
        "the page is still asked"
    );
    leaves(&h, &tab, true);
    assert!(
        h.state().tab(tab.as_str()).is_none(),
        "{tab} closed once the page let it go"
    );
}

#[test]
fn tab_close_in_another_profile_answers_ok_while_its_page_asks_before_leaving() {
    closes_after_the_page_answers(work);
}

#[test]
fn tab_close_in_the_default_profile_answers_ok_while_its_page_asks_before_leaving() {
    closes_after_the_page_answers(|h| h.profile());
}

#[test]
fn tab_close_answers_ok_and_the_tab_stays_when_its_page_keeps_it() {
    let dir = tempfile::tempdir().expect("data dir");
    let h = harness(dir.path());
    let work = work(&h);
    let tab = opened(&h, &work, json!({}));
    asks_before_leaving(&h, &tab);
    let answer = apply(&h, json!([{"op": "tab.close", "tabs": [tab.as_str()]}]));
    assert_eq!(ok(&answer)[tab.as_str()], "asking", "{answer}");
    leaves(&h, &tab, false);
    assert!(h.state().tab(tab.as_str()).is_some(), "the page kept {tab}");
    h.engine
        .set_asks_before_leaving(h.live(&tab), false)
        .expect("the page lets go");
    let answer = apply(&h, json!([{"op": "tab.close", "tabs": [tab.as_str()]}]));
    assert_eq!(ok(&answer), &Value::Null, "{answer}");
    assert!(h.state().tab(tab.as_str()).is_none(), "{tab} closed");
}

#[test]
fn tab_close_of_several_tabs_waits_whole_while_one_page_asks() {
    let dir = tempfile::tempdir().expect("data dir");
    let h = harness(dir.path());
    let work = work(&h);
    let asks = opened(&h, &work, json!({}));
    let plain = opened(&h, &work, json!({}));
    asks_before_leaving(&h, &asks);
    let answer = apply(
        &h,
        json!([{"op": "tab.close", "tabs": [asks.as_str(), plain.as_str()]}]),
    );
    assert_eq!(
        ok(&answer),
        &json!({ asks.as_str(): "asking", plain.as_str(): "asking" }),
        "{answer}"
    );
    let again = apply(&h, json!([{"op": "tab.close", "tabs": [asks.as_str()]}]));
    assert_eq!(ok(&again)[asks.as_str()], "asking", "{again}");
    leaves(&h, &asks, true);
    for tab in [&asks, &plain] {
        assert!(h.state().tab(tab.as_str()).is_none(), "{tab} closed");
    }
}

#[test]
fn tab_close_in_another_profile_keeps_its_answer_without_outcomes() {
    let dir = tempfile::tempdir().expect("data dir");
    let h = harness(dir.path());
    let work = work(&h);
    let tab = opened(&h, &work, json!({}));
    let pinned = opened(&h, &work, json!({"pin": "row"}));
    let answer = apply(
        &h,
        json!([{"op": "tab.close", "tabs": [tab.as_str(), pinned.as_str()]}]),
    );
    assert_eq!(ok(&answer), &Value::Null, "{answer}");
    assert_eq!(
        answer["results"][0],
        json!({"op": "tab.close", "tabs": [tab.as_str(), pinned.as_str()]}),
        "{answer}"
    );
    let state = h.state();
    assert!(state.tab(tab.as_str()).is_none());
    assert!(
        !state
            .tab(pinned.as_str())
            .expect("a pinned tab stays")
            .page
            .has_page()
    );
}

fn grouped(h: &Harness, tab: &TabId) -> GroupId {
    h.act(Action::GroupTabs {
        tabs: vec![tab.clone()],
        name: "Reading".into(),
        pinned: false,
    })
    .group
    .expect("a group")
}

fn group_goes_after_the_page_answers(op: &str) {
    let dir = tempfile::tempdir().expect("data dir");
    let h = harness(dir.path());
    let work = work(&h);
    let tab = opened(&h, &work, json!({}));
    let group = grouped(&h, &tab);
    asks_before_leaving(&h, &tab);
    let answer = apply(&h, json!([{"op": op, "group": group.as_str()}]));
    assert_eq!(ok(&answer)[tab.as_str()], "asking", "{answer}");
    leaves(&h, &tab, true);
    assert!(h.state().group(group.as_str()).is_none(), "{group} went");
    assert!(h.state().tab(tab.as_str()).is_none(), "{tab} closed");
}

#[test]
fn group_close_in_another_profile_answers_ok_while_a_page_asks_before_leaving() {
    group_goes_after_the_page_answers("group.close");
}

#[test]
fn group_delete_in_another_profile_answers_ok_while_a_page_asks_before_leaving() {
    group_goes_after_the_page_answers("group.delete");
}

#[test]
fn tab_sleep_of_a_pinned_tab_reports_asking_while_its_page_asks_before_leaving() {
    let dir = tempfile::tempdir().expect("data dir");
    let h = harness(dir.path());
    let work = work(&h);
    let pinned = opened(&h, &work, json!({"pin": "row"}));
    asks_before_leaving(&h, &pinned);
    let answer = apply(&h, json!([{"op": "tab.sleep", "tabs": [pinned.as_str()]}]));
    assert_eq!(ok(&answer)[pinned.as_str()], "asking", "{answer}");
    leaves(&h, &pinned, true);
    let state = h.state();
    let kept = state.tab(pinned.as_str()).expect("a pinned tab stays");
    assert!(!kept.page.has_page(), "{pinned} unloaded");
}
