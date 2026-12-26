use super::*;
use ed25519_dalek::{Signer, SigningKey};

fn proof(seed: u8, challenge: &Value) -> Value {
    let key = SigningKey::from_bytes(&[seed; 32]);
    let signature = key.sign(challenge["challenge"].as_str().unwrap().as_bytes());
    json!({"publicKey":URL_SAFE_NO_PAD.encode(key.verifying_key().as_bytes()),"signature":URL_SAFE_NO_PAD.encode(signature.to_bytes())})
}

#[test]
fn separate_agents_require_a_fresh_proof_and_keep_independent_grants() {
    let _scope = crate::control_scope::ControlScope::isolated();
    let dir = tempfile::tempdir().unwrap();
    let (app, gate) = super::super::tests::settling_rig_in(Some(dir.path().into()));
    app.dispatch_action(ardia_state::Action::UpdateSettings {
        patch: ardia_state::settings::SettingsPatch::new().set("cliControl", true),
        from_sync: false,
    })
    .unwrap();
    let mut approval = ControlPeer::unknown(42).approval("tool", 1.0, None);
    approval.access = Access::Agents(Default::default());
    crate::control_approvals::add(dir.path(), approval.clone(), 1.0).unwrap();
    let mut peers = Vec::new();
    for connection in 1..=5 {
        let (handle, other) = PeerHandle::pair();
        peers.push(other);
        app.register_live(
            &gate,
            connection,
            Grant {
                key: Some("tool".into()),
                scoped: Some(approval.clone()),
                ..Default::default()
            },
            handle,
        )
        .unwrap();
    }
    let challenge = |id| {
        app.agent_access(id, "access.challenge", &json!({}))
            .unwrap()
    };
    let identify = |id, p: &Value| app.agent_access(id, "access.identify", p);
    let visible = |id| {
        app.answer_control_from(id, "profiles.list", &json!({}))
            .unwrap()
            .as_array()
            .unwrap()
            .len()
    };
    assert_eq!(visible(1), 0);
    let a = proof(1, &challenge(1));
    let b = proof(2, &challenge(2));
    assert!(identify(2, &a).is_err());
    assert!(identify(2, &b).is_err());
    assert!(identify(1, &a).unwrap()["new"].as_bool().unwrap());
    assert!(identify(1, &a).is_err());
    assert!(
        app.agent_access(1, "access.challenge", &Value::Null)
            .is_err()
    );
    assert_eq!(visible(1), 0);
    let key = format!("agent:{}:tool", a["publicKey"].as_str().unwrap());
    app.change_profile_access(&key, Some("Default"), "always")
        .unwrap();
    assert_eq!(visible(1), 1);
    assert!(app.scoped_endpoint(1, &json!({})).is_ok());
    assert!(app.scoped_endpoint(2, &json!({})).is_err());
    identify(2, &proof(2, &challenge(2))).unwrap();
    assert_eq!(visible(2), 0);
    let c = proof(1, &challenge(3));
    assert_eq!(identify(3, &c).unwrap()["new"], false);
    assert_eq!(visible(3), 1);
    let expired = proof(3, &challenge(4));
    gate.state
        .lock()
        .live
        .get_mut(&4)
        .unwrap()
        .challenge
        .as_mut()
        .unwrap()
        .1 -= Duration::from_secs(61);
    assert!(identify(4, &expired).is_err());
    let old = proof(3, &challenge(4));
    challenge(4);
    assert!(identify(4, &old).is_err());
    let data = "Default".to_owned();
    app.change_profile_access(&key, Some(&data), "ask").unwrap();
    assert!(!app.control_connection_live(1));
    let bkey = format!("agent:{}:tool", b["publicKey"].as_str().unwrap());
    app.change_profile_access(&bkey, Some(&data), "ask")
        .unwrap();
    gate.state
        .lock()
        .temporary
        .insert((key.clone(), data.clone()), now_seconds() + 60.0);
    assert_eq!(visible(3), 1);
    assert_eq!(visible(2), 0);
    app.revoke_control_key(dir.path(), &key).unwrap();
    assert!(!app.control_connection_live(3));
    assert!(app.control_connection_live(2));
    assert_eq!(identify(5, &proof(1, &challenge(5))).unwrap()["new"], true);
    assert_eq!(visible(5), 0);
    app.revoke_control_key(dir.path(), "tool").unwrap();
    assert!(!app.control_connection_live(2));
    assert!(!app.control_connection_live(5));
}
