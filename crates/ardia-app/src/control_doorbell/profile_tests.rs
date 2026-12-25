use super::*;

#[test]
fn deny_overrides_every_temporary_grant_and_expiry_never_widens_access() {
    for once in [false, true] {
        for timed in [None, Some(9.0), Some(10.0), Some(11.0)] {
            assert_eq!(deadline(None, once, timed, 10.0), None);
            assert_eq!(
                deadline(Some(&ProfileAccess::Always), once, timed, 10.0),
                Some(None)
            );
            let ask = |now| deadline(Some(&ProfileAccess::Ask), once, timed, now);
            assert_eq!(ask(10.0).is_some(), once || timed == Some(11.0));
            assert_eq!(ask(11.0).is_some(), once);
        }
    }
}

#[test]
#[cfg(unix)]
fn explicit_profile_questions_apply_to_one_connection_or_one_program() {
    let _scope = crate::control_scope::ControlScope::isolated();
    let (app, _) = super::super::tests::coordinator_with_control(true);
    let state = app.store().snapshot();
    let id = state.profile_order[0].clone();
    let data = crate::reconcile::canonical_profile_folder(&state, &id);
    let gate = app.control_gate();
    let mut peers = Vec::new();
    for (connection, program) in [(1, "first"), (2, "first"), (3, "second")] {
        let (handle, other) = PeerHandle::pair();
        peers.push(other);
        let mut entry = ControlPeer::unknown(12).approval(program, 0.0, None);
        entry.access = Access::Profiles(BTreeMap::from([(data.clone(), ProfileAccess::Ask)]));
        app.register_live(
            &gate,
            connection,
            Grant {
                key: Some(entry.key.clone()),
                scoped: Some(entry),
                ..Default::default()
            },
            handle,
        )
        .unwrap();
    }
    let visible = |connection| app.allowed_data(connection).unwrap().contains_key(&data);
    assert!(!visible(1));
    let request = |connection, choice: Option<usize>| {
        let (send, recv) = std::sync::mpsc::channel();
        app.set_waker(move || {
            let _ = send.send(());
        });
        let browser = app.clone();
        let params = json!({"profile":id});
        let pending =
            std::thread::spawn(move || browser.request_profile_access(connection, &params));
        let ask = loop {
            recv.recv_timeout(Duration::from_secs(10)).unwrap();
            app.pump();
            if let Some(ask) = gate.state.lock().prompts.showing() {
                break ask;
            }
            assert!(!pending.is_finished());
        };
        if choice.is_none() {
            app.control_closed(connection);
        } else {
            app.answer_control_peer(ask, PromptResult::Chose(choice));
        }
        let result = pending.join().unwrap();
        app.pump();
        if choice.is_none() {
            assert!(
                app.take_effects()
                    .contains(&crate::coordinator::ShellEffect::DismissControlPeer { ask })
            );
            app.answer_control_peer(ask, PromptResult::Chose(None));
        }
        result
    };
    assert!(request(1, Some(2)).is_err());
    assert!(!visible(1));
    request(1, Some(0)).unwrap();
    assert!(visible(1) && !visible(2) && !visible(3));
    app.control_closed(1);
    assert!(!visible(2));
    request(2, Some(1)).unwrap();
    assert!(visible(2) && !visible(3));
    let pending_reply = app.profile_reply_permit(2);
    assert!(pending_reply());
    gate.state
        .lock()
        .temporary
        .insert(("first".into(), data.clone()), now_seconds() - 1.0);
    assert!(!visible(2));
    assert!(!pending_reply());
    assert!(request(3, None).is_err());
    assert!(gate.state.lock().profile_questions.is_empty());
    assert!(gate.state.lock().prompts.showing().is_none());
}

#[test]
#[cfg(unix)]
fn scoped_socket_shares_data_but_never_admits_a_new_profile_or_global_operation() {
    let _scope = crate::control_scope::ControlScope::isolated();
    let (app, _) = super::super::tests::coordinator_with_control(true);
    app.start();
    app.pump();
    let initial = app.store().snapshot();
    assert!(!initial.window_order.is_empty());
    let personal = initial.profile_order[0].clone();
    let shared = app
        .answer_control(
            "profiles.create",
            &json!({"name":"Shared","shareDataWith":personal}),
        )
        .unwrap();
    let denied = app
        .answer_control("profiles.create", &json!({"name":"Business"}))
        .unwrap();
    let mut entry = ControlPeer::unknown(12).approval("program", 0.0, None);
    entry.access = Access::Profiles(BTreeMap::from([(
        crate::reconcile::canonical_profile_folder(&initial, &personal),
        ProfileAccess::Always,
    )]));
    let (handle, _other) = PeerHandle::pair();
    app.register_live(
        &app.control_gate(),
        3,
        Grant {
            key: Some(entry.key.clone()),
            scoped: Some(entry),
            ..Default::default()
        },
        handle,
    )
    .unwrap();
    let call = |method, params| app.answer_control_from(3, method, &params);
    let profiles = call("profiles.list", json!({})).unwrap();
    assert_eq!(profiles.as_array().unwrap().len(), 2);
    assert!(
        profiles
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["id"] == shared["id"])
    );
    assert!(!profiles.to_string().contains("Business"));
    for method in [
        "settings.set",
        "profiles.create",
        "apply",
        "run",
        "quit",
        "subscribe",
        "devtools.attach",
        "workspace",
        "windows",
        "future.method",
    ] {
        assert_eq!(
            call(method, json!({})).unwrap_err().code,
            "refused",
            "{method}"
        );
    }
    assert!(
        call(
            "tabs.open",
            json!({"profile":denied["id"],"url":"https://denied.test/"})
        )
        .is_err()
    );
    let opened = call(
        "tabs.open",
        json!({"profile":personal,"url":"https://allowed.test/"}),
    )
    .unwrap();
    for url in ["file:///tmp/example", "ardia://history"] {
        assert!(call("tabs.navigate", json!({"tab":opened["tab"],"url":url})).is_err());
    }
    let row = call("tabs.get", json!({"tab":opened["tab"]})).unwrap();
    assert_eq!(row["profile"], json!(personal));
    assert_eq!(
        call("tabs.list", json!({"profile":"Business"})).unwrap(),
        json!([])
    );
    let gate = app.control_gate();
    let mut state = gate.state.lock();
    let live = state.live.get_mut(&3).unwrap();
    live.grant.scoped.as_mut().unwrap().access = Access::Profiles(Default::default());
    drop(state);
    assert!(call("tabs.get", json!({"tab":opened["tab"]})).is_err());
    assert_eq!(call("tabs.list", json!({})).unwrap(), json!([]));
}

#[test]
#[cfg(unix)]
fn removing_one_profile_drops_only_its_endpoint_and_cancels_queued_data() {
    let _scope = crate::control_scope::ControlScope::isolated();
    let dir = tempfile::tempdir().unwrap();
    let (app, gate) = super::super::tests::settling_rig_in(Some(dir.path().into()));
    app.dispatch_action(ardia_state::Action::UpdateSettings {
        patch: ardia_state::settings::SettingsPatch::new().set("cliControl", true),
        from_sync: false,
    })
    .unwrap();
    let personal = app.store().snapshot().profile_order[0].clone();
    let business = app
        .answer_control("profiles.create", &json!({"name":"Business"}))
        .unwrap();
    let state = app.store().snapshot();
    let business_id = target(&state, &json!({"profile":business["id"]})).unwrap();
    let mut approval = ControlPeer::unknown(42).approval("tool", 1.0, None);
    approval.access = Access::Profiles(BTreeMap::from([
        (
            crate::reconcile::canonical_profile_folder(&state, &personal),
            ProfileAccess::Always,
        ),
        (
            crate::reconcile::canonical_profile_folder(&state, &business_id),
            ProfileAccess::Always,
        ),
    ]));
    crate::control_approvals::add(dir.path(), approval.clone(), 1.0).unwrap();
    let mut peers = Vec::new();
    for (id, profile) in [(1, &personal), (2, &business_id)] {
        let (handle, other) = PeerHandle::pair();
        peers.push(other);
        app.register_live(
            &gate,
            id,
            Grant {
                key: Some("tool".into()),
                scoped: Some(approval.clone()),
                ..Default::default()
            },
            handle,
        )
        .unwrap();
        assert!(app.scoped_endpoint(id, &json!({})).is_err());
        let (path, until) = app
            .scoped_endpoint(id, &json!({"profile":profile}))
            .unwrap();
        assert!(
            std::path::Path::new(&path)
                .ends_with(crate::reconcile::canonical_profile_folder(&state, profile))
        );
        assert_eq!(until, None);
        app.claim_control_token_scope(id).unwrap();
    }
    assert!(
        app.scoped_endpoint(1, &json!({"profile":business_id}))
            .is_err()
    );
    let queued = app.profile_reply_permit(1);
    app.change_profile_access(
        "tool",
        Some(&crate::reconcile::canonical_profile_folder(
            &state,
            &business_id,
        )),
        "deny",
    )
    .unwrap();
    assert!(!queued());
    assert!(app.control_connection_live(1));
    assert!(!app.control_connection_live(2));
    assert!(app.scoped_endpoint(1, &json!({})).is_ok());
    assert!(
        app.scoped_endpoint(1, &json!({"profile":business_id}))
            .is_err()
    );
}

#[test]
fn profile_aliases_have_one_permission_key() {
    use ardia_state::profiles::chromium_profile_folder as folder;
    assert_eq!(folder(""), folder("Default"));
    assert_eq!(folder("42"), folder("Profile 42"));
    assert_ne!(folder("42"), folder("43"));
}
