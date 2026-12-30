use std::collections::BTreeMap;

use mobile_sync::companion::view::build_view;
use serde_json::{Value, json};
use state::model::TabPin;
use state::sync_engine::Clock;
use state::sync_engine::scope::{
    Adapter, ScopeOptions, ScopeState, SyncScopeArgs, Transport, sync_scope,
};

use crate::adapters::data_engine::fake;
use crate::adapters::tests_support::MemoryTransport;
use crate::adapters::{app_adapters, pinned};
use crate::rebase_tests::{create_profile, default_profile, fresh_state};
use crate::tests::{fresh_store, open_win};

const NAME: &str = "tilefold:n:work";

fn tile_logs(rename_at: i64) -> Vec<String> {
    let a = MemoryTransport::default();
    let b = MemoryTransport::default();
    let tile = |key: &str| {
        let url = format!("https://{key}.example/");
        json!({"g": null, "u": url, "t": null, "i": null, "ti": "", "pos": key})
    };
    a.inject_at(
        "test",
        "a",
        10,
        vec![
            ("pin:t:a", tile("a")),
            ("pin:t:b", tile("b")),
            ("pin:t:c", tile("c")),
            ("pin:t:d", tile("d")),
            ("tilefold:a", json!({"f": "work"})),
            ("tilefold:b", json!({"f": "work"})),
            (NAME, json!({"n": "Work"})),
        ],
    );
    a.inject_at(
        "test",
        "a",
        30,
        vec![
            ("tilefold:a", Value::Null),
            ("tilefold:b", Value::Null),
            (NAME, Value::Null),
        ],
    );
    b.inject_at(
        "test",
        "b",
        rename_at,
        vec![
            ("tilefold:c", json!({"f": "work"})),
            ("tilefold:d", json!({"f": "work"})),
            (NAME, json!({"n": "Project"})),
        ],
    );
    payloads(a, b)
}

fn payloads(a: MemoryTransport, b: MemoryTransport) -> Vec<String> {
    [a, b]
        .into_iter()
        .flat_map(|source| source.read("test", &[]).unwrap().files)
        .map(|(_, payload)| payload)
        .collect()
}

fn schedules() -> impl Iterator<Item = ([usize; 3], u8)> {
    [
        [0, 2, 1],
        [0, 1, 2],
        [1, 0, 2],
        [1, 2, 0],
        [2, 0, 1],
        [2, 1, 0],
    ]
    .into_iter()
    .flat_map(|order| (0..4).map(move |cuts| (order, cuts)))
}

fn replay(
    logs: &[String],
    order: [usize; 3],
    cuts: u8,
    device: &str,
    mut adapters: Vec<Box<dyn Adapter>>,
) -> ScopeState {
    let folder = MemoryTransport::default();
    let mut scope = ScopeState {
        await_remote: Some(true),
        ..ScopeState::default()
    };
    let now = || 100;
    let mut clock = Clock::with_now(device, None, now);
    let mut sync = || {
        sync_scope(SyncScopeArgs {
            scope: "test",
            state: &mut scope,
            transport: &folder,
            adapters: &mut adapters,
            clock: &mut clock,
            device,
            now: &now,
            options: ScopeOptions {
                monotonic: || 100.0,
                through_sleep: &now,
                ..ScopeOptions::default()
            },
        })
        .unwrap();
    };
    for (i, index) in order.into_iter().enumerate() {
        folder.write("test", &logs[index]).unwrap();
        if cuts & (1 << i) != 0 {
            sync();
        }
    }
    sync();
    for log in logs {
        folder.write("test", log).unwrap();
    }
    sync();
    assert!(scope.joined);
    assert_eq!(scope.vv["a"], 2);
    assert_eq!(scope.vv["b"], 1);
    scope
}

fn replica(
    device: &str,
    logs: &[String],
    order: [usize; 3],
    cuts: u8,
    parked: bool,
) -> BTreeMap<String, TabPin> {
    let profile = default_profile();
    let store = fresh_store(device);
    let shown = if parked {
        create_profile(&store, "Other")
    } else {
        profile.clone()
    };
    open_win(&store, &shown, None);
    let (cx, _) = fake::context((*store.snapshot()).clone(), device);
    let scope = replay(
        logs,
        order,
        cuts,
        device,
        pinned::adapters(&cx, &profile, true),
    );
    assert!(scope.records["tilefold:a"].v.is_null());
    assert!(scope.records["tilefold:b"].v.is_null());
    assert!(matches!(scope.records[NAME].o.0.as_str(), "a" | "b"));
    let state = cx.host.state();
    if parked {
        return state.persisted.parked_pins[&profile]
            .tabs
            .iter()
            .map(|t| (t.id.clone(), t.snapshot.pin.clone().unwrap()))
            .collect();
    }
    state
        .tabs
        .values()
        .filter_map(|t| Some((t.pin_key().to_owned(), t.pin.clone()?)))
        .collect()
}

#[test]
fn tile_folder_convergence_after_concurrent_move_rename_and_removal() {
    for (rename_at, expected) in [(20, ""), (40, "Project")] {
        let logs = tile_logs(rename_at);
        let joined = replica("joined", &logs, [0, 1, 2], 0, false);
        assert_eq!(joined.len(), 4);
        for key in ["a", "b"] {
            assert_eq!(joined[key], TabPin::TILE);
        }
        for key in ["c", "d"] {
            let folder = joined[key].folder().unwrap();
            assert_eq!(folder.id, "work");
            assert_eq!(folder.name, expected);
        }
        for (order, cuts) in schedules() {
            for parked in [false, true] {
                assert_eq!(
                    replica("peer", &logs, order, cuts, parked),
                    joined,
                    "{order:?}, cuts {cuts}, rename at {rename_at}, parked {parked}"
                );
            }
        }
    }
}

#[test]
fn space_rename_and_removal_survive_a_concurrent_reorder() {
    let a = MemoryTransport::default();
    let b = MemoryTransport::default();
    a.inject_at(
        "test",
        "a",
        10,
        vec![
            ("prof:work", json!({"n": "Work"})),
            ("prof:home", json!({"n": "Home"})),
            ("prof:old", json!({"n": "Old"})),
            ("dev:a", json!({"o": ["work", "home", "old"]})),
        ],
    );
    a.inject_at(
        "test",
        "a",
        30,
        vec![
            ("prof:work", json!({"n": "Project"})),
            ("prof:old", Value::Null),
        ],
    );
    b.inject_at(
        "test",
        "b",
        20,
        vec![("dev:b", json!({"o": ["old", "home", "work"]}))],
    );
    let logs = payloads(a, b);
    for (order, cuts) in schedules() {
        let (cx, _) = fake::context(fresh_state(), "peer");
        let scope = replay(&logs, order, cuts, "peer", app_adapters(&cx, false));
        assert!(scope.records["prof:old"].v.is_null());
        let scopes = [("app".into(), scope)].into_iter().collect();
        let view = build_view(&scopes, "phone");
        let names: Vec<_> = view.profiles.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["Home", "Project"], "{order:?}, cuts {cuts}");
    }
}
