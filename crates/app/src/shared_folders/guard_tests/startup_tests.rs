use super::*;

pub(super) fn refusal(error: crate::ipc::ControlError, loading: bool, method: &str) {
    assert_eq!(error.code, "refused", "{method}: {error:?}");
    assert!(
        error.message.contains("shared folder"),
        "{method}: {error:?}"
    );
    assert_eq!(
        error.message.contains("try again"),
        loading,
        "{method}: {error:?}"
    );
}

#[test]
fn navigating_or_changing_a_shared_link_checks_the_folder_before_dispatch() {
    let _scope = crate::control_scope::ControlScope::isolated();
    let (mac, held) = mac("cold-link", true);
    let id = &mac.members[0];
    mac.app
        .dispatch_action(Action::ActivateTab { tab: id.clone() })
        .unwrap();
    mac.pump();
    mac.app
        .store
        .edit(|state| {
            let mut state = state.clone();
            let tab = Arc::make_mut(Arc::make_mut(&mut state.tabs).get_mut(id).unwrap());
            tab.url = "about:blank".into();
            tab.pinned_url = None;

            Some((state, ()))
        })
        .unwrap();
    let before = mac.app.store.snapshot().tabs[id].url.clone();
    let check = |loading| {
        for method in ["tabs.navigate", "tabs.back", "tabs.forward"] {
            let mut params = json!({"tab":id.as_str()});
            if method == "tabs.navigate" {
                params["url"] = json!("https://changed.example/");
            }
            refusal(
                mac.app.answer_control(method, &params).unwrap_err(),
                loading,
                method,
            );
        }
        for method in ["run", "eval_command"] {
            for command in [
                "back",
                "forward",
                "closeTab",
                "closeTabGroup",
                "replacePinnedUrl",
            ] {
                let params = json!({"command":command});
                refusal(
                    mac.app.answer_control(method, &params).unwrap_err(),
                    loading,
                    command,
                );
            }
        }
    };
    check(true);
    held.unwrap().let_go();
    mac.pump_until(Mac::bound);
    assert_eq!(mac.app.store.snapshot().tabs[id].url, before);
    check(false);
    mac.app.begin_shutdown();
}

fn nest_members(mac: &Mac) {
    mac.app
        .store
        .edit(|state| {
            let mut state = state.clone();
            Arc::make_mut(&mut state.settings).cli_control = true;
            let mut child = (*state.groups[&mac.group]).clone();
            child.parent_id = Some(mac.group.clone());
            child.id = GroupId::new("nested");
            child.name = "Inner".into();
            child.pin_key = None;
            child.tab_ids = mac.members.clone();
            Arc::make_mut(&mut state.groups).insert(child.id.clone(), Arc::new(child));
            Some((state, ()))
        })
        .unwrap();
}

#[test]
fn apply_protects_sources_destinations_and_nested_groups_as_folders_load() {
    let _scope = crate::control_scope::ControlScope::isolated();
    let (mac, held) = mac("cold-batch", true);
    nest_members(&mac);
    let tab = mac.members[0].as_str();
    let root = mac.group.as_str();
    let url = "https://changed.example/";
    let state = mac.app.store.snapshot();
    let home = state
        .active_tab(state.tabs[&mac.members[0]].window_id.as_str())
        .unwrap();
    let local = mac
        .app
        .store
        .dispatch(Action::GroupTabs {
            tabs: vec![home.id.clone()],
            name: "Local".into(),
            pinned: false,
        })
        .unwrap()
        .group
        .unwrap();
    let batch = mac
        .app
        .answer_control(
            "apply",
            &json!({"ops":[
                {"op":"group.update","group":local,"name":"Renamed"},
                {"op":"group.update","group":root,"name":"Changed"},
                {"op":"open","urls":[url]}
            ]}),
        )
        .unwrap();
    assert_eq!(batch["applied"], 1, "{batch}");
    assert_eq!(batch["error"]["index"], 1, "{batch}");
    assert_eq!(batch["error"]["code"], "refused", "{batch}");
    let check = |loading| {
        for op in [
            json!({"op":"open","urls":[url],"group":root}),
            json!({"op":"open","urls":[url],"before":tab}),
            json!({"op":"tab.move","tabs":[tab],"group":null}),
            json!({"op":"tab.pin","tabs":[tab]}),
            json!({"op":"tab.unpin","tabs":[tab]}),
            json!({"op":"tab.close","tabs":[tab]}),
            json!({"op":"tab.rename","tab":tab,"title":"Changed"}),
            json!({"op":"group.create","urls":[url],"parent":"nested"}),
            json!({"op":"group.update","group":"nested","name":"Changed"}),
            json!({"op":"group.move","group":"nested","parent":null}),
            json!({"op":"group.ungroup","group":root}),
            json!({"op":"group.close","group":root}),
            json!({"op":"group.delete","group":root}),
        ] {
            let result = mac
                .app
                .answer_control("apply", &json!({"ops":[op]}))
                .unwrap();
            assert_eq!(result["applied"], 0, "{op}: {result}");
            assert_eq!(result["error"]["code"], "refused", "{op}: {result}");
            let message = result["error"]["message"].as_str().unwrap();
            assert_eq!(message.contains("try again"), loading, "{op}: {message}");
        }
    };
    check(true);
    held.unwrap().let_go();
    mac.pump_until(Mac::bound);
    mac.pump();
    let state = mac.app.store.snapshot();
    assert_eq!(state.groups[&local].name, "Renamed");
    assert_eq!(state.groups[&mac.group].name, "Team Links");
    assert!(!state.tabs.values().any(|t| t.url == url));
    check(false);
    mac.app.begin_shutdown();
}

fn request_delete(mac: &Mac) -> std::sync::mpsc::Receiver<Result<Value, crate::ipc::ControlError>> {
    use crate::control_ops::table::{Run, find};
    let Run::Later(delete) = find("profiles.delete").unwrap().run else {
        panic!()
    };
    let (send, receive) = std::sync::mpsc::channel();
    delete(
        &mac.app,
        0,
        json!({"profile":"default"}),
        Box::new(move |answer| assert!(send.send(answer).is_ok())),
    );
    receive
}

fn refused_delete(mac: &Mac, loading: bool) {
    refusal(
        request_delete(mac).try_recv().unwrap().unwrap_err(),
        loading,
        "profiles.delete",
    );
}

#[test]
fn profile_deletion_checks_shared_folders_before_asking() {
    let _scope = crate::control_scope::ControlScope::isolated();
    let (mac, held) = mac("cold-profile", true);
    mac.app
        .answer_control("profiles.create", &json!({"name":"Work"}))
        .unwrap();
    refused_delete(&mac, true);
    held.unwrap().let_go();
    mac.pump_until(Mac::bound);
    refused_delete(&mac, false);
    mac.app.begin_shutdown();
}

#[test]
fn sharing_a_folder_during_profile_deletion_distinguishes_refusal_from_cancellation() {
    let _scope = crate::control_scope::ControlScope::isolated();
    let (mac, _) = mac("share-during-delete", false);
    mac.pump_until(Mac::bound);
    mac.app
        .answer_control("profiles.create", &json!({"name":"Work"}))
        .unwrap();
    let profile = ProfileId::new("default");
    let folders = crate::sync_engine::ui_bridge::shared_folders(&mac.app).unwrap();
    let path = folders.bound(&profile, &mac.key).unwrap().path;
    for yes in [false, true] {
        assert!(folders.unbind(&profile, &mac.key));
        mac.app.hold_confirmations();
        let reply = request_delete(&mac);
        mac.pump_until(|m| m.app.held_confirmations() == 1);
        assert!(folders.bind(&profile, &mac.key, &path, None));
        mac.app.answer_held_confirmations(yes);
        mac.pump();
        let result = reply.try_recv().unwrap();
        assert!(mac.app.store.snapshot().profiles.contains_key(&profile));
        if yes {
            assert_eq!(result, request_delete(&mac).try_recv().unwrap());
            refusal(result.unwrap_err(), false, "profiles.delete");
        } else {
            assert_eq!(result.unwrap(), json!({"deleted":false}));
        }
    }
    mac.app.begin_shutdown();
}

#[test]
fn routing_into_a_shared_group_checks_new_rules_saved_targets_and_fallbacks() {
    let _scope = crate::control_scope::ControlScope::isolated();
    let (mac, held) = mac("cold-traffic", true);
    let target = json!({"profile":"default","group":mac.key,"open":"tab"});
    let mut off = target.clone();
    off["enabled"] = json!(false);
    let saved = mac.app.answer_control("airTraffic.addRule", &off).unwrap();
    let check = |loading| {
        for (method, params) in [
            ("airTraffic.addRule", target.clone()),
            (
                "airTraffic.updateRule",
                json!({"id":saved["id"],"enabled":true}),
            ),
            ("airTraffic.setFallback", target.clone()),
        ] {
            refusal(
                mac.app.answer_control(method, &params).unwrap_err(),
                loading,
                method,
            );
        }
    };
    check(true);
    held.unwrap().let_go();
    mac.pump_until(Mac::bound);
    check(false);
    mac.app.begin_shutdown();
}

#[test]
fn moving_a_shared_link_into_a_tile_folder_checks_the_source() {
    let _scope = crate::control_scope::ControlScope::isolated();
    let (mac, held) = mac("cold-tile", true);
    let state = mac.app.store.snapshot();
    let window = &state.tabs[&mac.members[0]].window_id;
    let home = &state.active_tab(window.as_str()).unwrap().id;
    let local = mac
        .app
        .answer_control("pins.createFolder", &json!({"tabs":[home]}))
        .unwrap();
    let tab = mac.members[0].as_str();
    let check = |loading| {
        for (method, params) in [
            ("pins.createFolder", json!({"tabs":[tab]})),
            (
                "pins.addToFolder",
                json!({"folder":local["id"],"tabs":[tab]}),
            ),
        ] {
            refusal(
                mac.app.answer_control(method, &params).unwrap_err(),
                loading,
                method,
            );
        }
    };
    check(true);
    held.unwrap().let_go();
    mac.pump_until(Mac::bound);
    check(false);
    mac.app.begin_shutdown();
}

#[test]
fn changing_a_pin_before_folders_load() {
    let _scope = crate::control_scope::ControlScope::isolated();
    let (mac, held) = mac("cold-pin", true);
    let tab = mac.members[0].clone();
    mac.app
        .dispatch_action(Action::ActivateTab { tab: tab.clone() })
        .unwrap();
    mac.app
        .dispatch_action(Action::UpdatePage {
            tab: tab.clone(),
            update: state::PageUpdate {
                url: Some("https://elsewhere.example/".into()),
                ..Default::default()
            },
        })
        .unwrap();
    mac.pump();
    let params = json!({"command":"replacePinnedUrl"});
    let home = || mac.app.store.snapshot().tabs[&tab].pinned_url.clone();
    let before = home();
    let cold = mac.app.answer_control("run", &params);
    mac.pump();
    assert_eq!(home(), before);
    held.unwrap().let_go();
    mac.pump_until(Mac::bound);
    let warm = mac.app.answer_control("run", &params);
    refusal(warm.unwrap_err(), false, "replacePinnedUrl");
    mac.app.begin_shutdown();
    assert_eq!(before, home());
    refusal(cold.unwrap_err(), true, "replacePinnedUrl");
}

#[test]
fn a_parked_target_is_still_a_shared_folder() {
    let _scope = crate::control_scope::ControlScope::isolated();
    let (mac, held) = mac("parked-route", true);
    nest_members(&mac);
    let store = mac.app.store();
    let window = store.snapshot().tabs[&mac.members[0]].window_id.clone();
    let profile = store
        .dispatch(Action::CreateProfile {
            name: "Work".into(),
            color: None,
            icon: None,
        })
        .unwrap()
        .profile
        .unwrap();
    mac.app.open_home_window_now(Some(profile));
    store.dispatch(Action::CloseWindow { window }).unwrap();
    assert!(!mac.has_group());
    let params = json!({"profile":"default","group":"nested","open":"tab"});
    let route = || mac.app.answer_control("airTraffic.setFallback", &params);
    refused_delete(&mac, true);
    let cold = route();
    held.unwrap().let_go();
    mac.pump_until(Mac::bound);
    refused_delete(&mac, false);
    let warm = route();
    mac.app.begin_shutdown();

    refusal(cold.unwrap_err(), true, "airTraffic.setFallback");
    refusal(warm.unwrap_err(), false, "airTraffic.setFallback");
}

#[test]
fn quitting_before_folders_load_never_opens_them_to_writes() {
    let _scope = crate::control_scope::ControlScope::isolated();
    let (mac, held) = mac("cold-quit", true);
    nest_members(&mac);
    held.unwrap().let_go();
    mac.app.begin_shutdown();
    let ops = json!({"ops":[{"op":"group.update","group":mac.group.as_str(),"name":"Changed"}]});
    let check = || {
        assert!(crate::sync_engine::ui_bridge::shared_folders(&mac.app).is_none());
        let answer = mac.app.answer_control("apply", &ops).unwrap();
        assert_eq!(answer["error"]["code"], "refused", "{answer}");
        assert_eq!(
            mac.app.store.snapshot().groups[&mac.group].name,
            "Team Links"
        );
    };
    check();
    mac.pump();
    check();
}

#[test]
fn startup_only_blocks_possible_shared_writes() {
    let _scope = crate::control_scope::ControlScope::isolated();
    let (mac, held) = mac("cold-local", true);
    let state = mac.app.store.snapshot();
    let tab = &mac.members[0];
    let window = &state.tabs[tab].window_id;
    let home = &state.active_tab(window.as_str()).unwrap().id;
    for id in [tab, home] {
        mac.app
            .answer_control(
                "tabs.navigate",
                &json!({"tab":id,"url":"https://safe.example/"}),
            )
            .unwrap();
    }
    mac.app
        .answer_control("sharedFolders.list", &json!({}))
        .unwrap();
    mac.app
        .answer_control("airTraffic.setFallback", &json!({"open":null}))
        .unwrap();
    let group = mac
        .app
        .store
        .dispatch(Action::GroupTabs {
            tabs: vec![home.clone()],
            name: "Local".into(),
            pinned: true,
        })
        .unwrap()
        .group
        .unwrap();
    let key = mac.app.store.snapshot().groups[&group].pin_key().to_owned();
    let route = || {
        mac.app.answer_control(
            "airTraffic.setFallback",
            &json!({"profile":"default","group":key,"open":"tab"}),
        )
    };
    refusal(route().unwrap_err(), true, "local while loading");
    held.unwrap().let_go();
    mac.pump_until(Mac::bound);
    route().unwrap();
    let folders = mac.app.bridge.lock().shared_folders.take();
    assert!(crate::sync_engine::ui_bridge::running(&mac.app).is_some());
    route().unwrap();
    mac.app.bridge.lock().shared_folders = folders;
    mac.app.begin_shutdown();
}

#[test]
fn folder_availability_wins_over_sync_state() {
    use crate::control_ops::shared_folders::FolderGuard;
    let _scope = crate::control_scope::ControlScope::isolated();
    let (mac, _) = mac("folder-availability", false);
    mac.pump_until(Mac::bound);
    let state = mac.app.store.snapshot();
    let (folders, engine) = {
        let bridge = mac.app.bridge.lock();
        (
            bridge.shared_folders.clone().unwrap(),
            bridge.sync_engine.clone().unwrap(),
        )
    };
    for installed in [false, true] {
        for running in [false, true] {
            for closed in [true, false] {
                {
                    let mut bridge = mac.app.bridge.lock();
                    bridge.shared_folders = installed.then(|| folders.clone());
                    bridge.sync_engine = running.then(|| engine.clone());
                    bridge.sync_init.closed = closed;
                }
                let guard = FolderGuard::new(&mac.app);
                assert_eq!(guard.protects(&state, &mac.group), installed || !running);
                assert_eq!(
                    matches!(guard, FolderGuard::Loading),
                    !installed && !running
                );
            }
        }
    }
    mac.app.begin_shutdown();
}
