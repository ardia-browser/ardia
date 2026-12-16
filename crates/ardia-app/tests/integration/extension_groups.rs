use ardia_app::control_scope::ControlScope;
use ardia_engine::{BrowserEngine, abi::decode_service_event, mock::MockCall};
use ardia_state::{Action, TabId};
use serde_json::{Value, json};

use crate::common::Harness;

fn strip(h: &Harness, tabs: &[(i32, Option<&str>)], groups: Value) {
    let tabs: Vec<_> = tabs
        .iter()
        .map(|(tab, group)| json!({"tab": tab, "pinned": false, "group": group}))
        .collect();
    let payload = json!({
        "profile": "/profiles/Default", "window": 37, "tabs": tabs, "groups": groups
    });
    h.engine
        .emit(decode_service_event("tabs.strip", &payload.to_string()));
    h.pump();
}

fn session(h: &Harness, id: &TabId) -> i32 {
    h.engine.tab_info(h.live(id)).unwrap().tab_id
}

fn agents() -> Value {
    json!([{"id": "token", "title": "Agents", "color": "blue", "collapsed": true}])
}

#[test]
fn extension_groups_reach_both_control_apis_and_follow_the_strip() {
    let _scope = ControlScope::isolated();
    let h = Harness::new("groups");
    let anchor = h.open_active("https://anchor.example/");
    let window = h.app.engine_window(&h.window()).unwrap();
    let profile = h.app.engine_profile(&h.profile()).unwrap();
    let page = h
        .engine
        .simulate_extension_tab(window, profile, "https://example.com/")
        .unwrap();
    let a = session(&h, &anchor);
    let b = h.engine.tab_info(page).unwrap().tab_id;
    let token = Some("token");
    let groups = || h.app.answer_control("tabGroups.list", &json!({})).unwrap();
    strip(&h, &[(a, None), (b, token)], agents());
    let listed = groups();
    assert_eq!(listed["total"], 1);
    let group = &listed["items"][0];
    assert_eq!(group["title"], "Agents");
    assert_eq!(group["color"], "blue");
    assert_eq!(group["collapsed"], true);
    let tabs = h.app.answer_control("tabs.list", &json!({})).unwrap();
    let tab = tabs
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["url"] == "https://example.com/")
        .unwrap();
    assert_eq!(tab["group"], group["id"]);
    assert_eq!(group["tabIds"], json!([tab["id"]]));
    assert_eq!(h.active(&h.window()), anchor);
    assert!(
        h.engine
            .calls()
            .iter()
            .any(|c| matches!(c, MockCall::Service { name, profile_dir, .. } if name == "ac_tabs_watch" && profile_dir.ends_with("/Default")))
    );

    strip(&h, &[(b, token), (a, None)], agents());
    let state = h.state();
    let order = &state.window(h.window().as_str()).unwrap().tab_ids;
    assert!(
        order.iter().position(|t| t.as_str() == tab["id"]).unwrap()
            < order.iter().position(|t| t == &anchor).unwrap()
    );
    let renamed = json!([{"id":"token", "title":"Done", "color":"red", "collapsed":false}]);
    strip(&h, &[(b, token), (a, token)], renamed.clone());
    let runs = h.app.reconcile_runs();
    strip(&h, &[(b, token), (a, token)], renamed.clone());
    assert_eq!(h.app.reconcile_runs(), runs);
    let after = groups();
    assert_eq!(after["total"], 1);
    let updated = &after["items"][0];
    assert_eq!(updated["id"], group["id"]);
    assert_eq!(updated["title"], "Done");
    assert_eq!(updated["color"], "red");
    assert_eq!(updated["collapsed"], false);
    assert_eq!(updated["tabIds"], json!([tab["id"], anchor]));
    strip(&h, &[(b, None), (a, token)], renamed);
    assert_eq!(groups()["items"][0]["tabIds"], json!([anchor]));
    strip(&h, &[(b, None), (a, None)], json!([]));
    assert_eq!(groups()["total"], 0);
}

#[test]
fn extension_groups_leave_native_and_pinned_tabs_alone() {
    let _scope = ControlScope::isolated();
    let h = Harness::new("native");
    let regular = h.open_active("https://regular.example/");
    let pinned = h.open_active("https://pinned.example/");
    let page = h.open_active("https://page.example/");
    let a = session(&h, &regular);
    let b = session(&h, &pinned);
    let c = session(&h, &page);
    h.act(Action::SetPin {
        tab: pinned.clone(),
        pin: Some(ardia_state::model::TabPin::TILE),
    });
    let native = h
        .act(Action::CreateGroup {
            tabs: vec![regular.clone()],
            name: "Agents".into(),
        })
        .group
        .unwrap();
    strip(
        &h,
        &[(a, None), (b, Some("token")), (c, Some("token"))],
        agents(),
    );
    assert_eq!(h.state().groups.len(), 2);
    assert!(h.state().group_of(pinned.as_str()).is_none());
    h.act(Action::CloseTabs {
        tabs: vec![page],
        last_closes_window: false,
    });
    strip(&h, &[(a, None), (c, Some("token"))], agents());
    assert_eq!(h.state().groups.len(), 1);
    assert_eq!(h.state().group_of(regular.as_str()).unwrap().id, native);
}

#[test]
fn extension_groups_use_the_latest_snapshot_when_a_tab_finishes_opening() {
    let _scope = ControlScope::isolated();
    let h = Harness::new("pending");
    let anchor = h.open_active("https://anchor.example/");
    let a = session(&h, &anchor);
    h.engine.defer_tab_opens(true);
    let page = h.open_active("https://pending.example/");
    let opening = h.live(&page);
    assert_eq!(session(&h, &page), 0);
    let b = a + 1;
    strip(&h, &[(a, None), (b, Some("token"))], agents());
    assert!(h.state().groups.is_empty());
    let updated = json!([{"id":"token", "title":"Ready", "color":"orange", "collapsed":false}]);
    strip(&h, &[(a, None), (b, Some("token"))], updated);
    h.engine.finish_tab_open(opening);
    h.pump();
    assert_eq!(session(&h, &page), b);
    let state = h.state();
    let group = state
        .group_of(page.as_str())
        .expect("the pending tab joined");
    assert_eq!(group.name, "Ready");
    assert_eq!(group.tab_ids, vec![page.clone()]);
    for (profile, private) in [("Profile Other", false), ("Default", true)] {
        let payload = json!({
            "profile": profile, "window": 37, "offTheRecord": private,
            "tabs": [{"tab":a,"group":"token","pinned":false}], "groups":agents()
        });
        h.engine
            .emit(decode_service_event("tabs.strip", &payload.to_string()));
        h.pump();
        assert!(h.state().group_of(anchor.as_str()).is_none());
        assert_eq!(h.state().group_of(page.as_str()).unwrap().id, group.id);
    }
}

#[test]
fn extension_groups_transfer_tabs_by_token_without_resetting_native_edits() {
    let _scope = ControlScope::isolated();
    let h = Harness::new("transfer");
    let one = h.open_active("https://one.example/");
    let two = h.open_active("https://two.example/");
    let a = session(&h, &one);
    let b = session(&h, &two);
    let mut groups = agents();
    let mut other = groups[0].clone();
    other["id"] = json!("other");
    groups.as_array_mut().unwrap().push(other.clone());
    strip(&h, &[(a, Some("token")), (b, Some("other"))], groups);
    let state = h.state();
    assert_eq!(state.groups.len(), 2);
    let target = state.group_of(two.as_str()).unwrap().id.clone();
    h.act(Action::UpdateGroup {
        group: target.clone(),
        patch: ardia_state::GroupPatch {
            collapsed: Some(false),
            ..Default::default()
        },
    });
    other["title"] = json!("Updated");
    strip(
        &h,
        &[(b, Some("other")), (a, Some("other"))],
        json!([other]),
    );
    let state = h.state();
    assert_eq!(state.groups.len(), 1);
    let group = state.groups.get(&target).unwrap();
    assert_eq!(group.tab_ids, vec![two, one]);
    assert!(!group.collapsed);
    assert_eq!(group.name, "Updated");
}

#[test]
fn extension_groups_reuse_restored_tokens_and_keep_unrelated_tabs_in_place() {
    let _scope = ControlScope::isolated();
    let h = Harness::new("restored");
    let one = h.open_active("https://one.example/");
    let two = h.open_active("https://two.example/");
    let order = h
        .state()
        .window(h.window().as_str())
        .unwrap()
        .tab_ids
        .clone();
    let first = order.iter().find(|t| **t == one || **t == two).unwrap();
    let restored = h
        .act(Action::CreateGroup {
            tabs: vec![first.clone()],
            name: "Saved".into(),
        })
        .group
        .unwrap();
    h.act(Action::UpdateGroup {
        group: restored.clone(),
        patch: ardia_state::GroupPatch {
            chromium_group_id: Some("token".into()),
            ..Default::default()
        },
    });
    strip(&h, &[(session(&h, first), Some("token"))], agents());
    let state = h.state();
    assert_eq!(state.groups.len(), 1);
    assert_eq!(state.groups[&restored].name, "Agents");
    assert_eq!(state.window(h.window().as_str()).unwrap().tab_ids, order);
}
