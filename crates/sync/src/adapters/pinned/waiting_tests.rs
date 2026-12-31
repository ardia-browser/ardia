use serde_json::{Value, json};
use state::BrowserState;
use state::actions::Action;
use state::sync_engine::scope::ScopeState;
use state::windows::WindowKind;

use super::{PinnedAdapter, pin_sync};
use crate::adapters::data_engine::fake;
use crate::adapters::tests_support::{MemoryTransport, run_cycle_with_clock};

#[test]
fn waiting_pin_sends_one_edit_with_a_usable_position() {
    const NOW: i64 = 1_790_000_000_000;
    const KEY: &str = "pin:t:mail";
    let positions = [
        json!("A0"),
        json!(""),
        json!("!"),
        json!("é"),
        json!(9),
        Value::Null,
        json!("0B"),
    ];
    for pos in positions {
        for (arrives, replaced) in [(false, false), (true, false), (true, true)] {
            let _clock = state::store::SteppedClock::from(NOW);
            let state = BrowserState::from_session(Default::default(), NOW);
            let profile = state.last_active_profile();
            let (cx, _) = fake::context(state, "AAAA");
            cx.host
                .dispatch(Action::OpenWindow {
                    kind: WindowKind::Main,
                    profile: Some(profile.clone()),
                    url: None,
                    frame: None,
                })
                .unwrap();
            let folder = MemoryTransport::default();
            let mut scope = ScopeState {
                joined: true,
                ..Default::default()
            };
            let mut cycle = |now| {
                let adapter = PinnedAdapter {
                    cx: cx.clone(),
                    profile: profile.clone(),
                };
                run_cycle_with_clock(
                    &folder,
                    "p:x",
                    &mut scope,
                    "AAAA",
                    vec![Box::new(adapter)],
                    &|| now,
                );
            };
            let mut pin = json!({
                "g": "work", "u": "https://mail.example/", "pos": pos,
                "t": null, "ti": "", "i": null
            });
            folder.inject_at("p:x", "BBBB", NOW, vec![(KEY, pin.clone())]);
            cycle(NOW);
            let state = cx.host.state();
            let deadline = pin_sync(&state, &profile)["mail"]["w"].as_i64().unwrap();
            let tab = state
                .tabs
                .values()
                .find(|tab| tab.pin_key() == "mail")
                .unwrap()
                .id
                .clone();
            cx.host
                .dispatch(Action::RenameTab {
                    tab,
                    title: Some("Inbox".into()),
                })
                .unwrap();
            let writes = || {
                folder
                    .all_ops()
                    .into_iter()
                    .filter_map(|(k, v)| (k == KEY).then_some(v))
                    .collect::<Vec<_>>()
            };
            let valid = pos == "0B";
            for now in [NOW - 1, NOW, deadline - 1] {
                cycle(now);
                let sent = writes();
                assert_eq!(sent.len(), 1 + usize::from(valid), "{sent:?}");
                if valid {
                    assert_eq!(sent[1]["pos"], pos);
                    assert_eq!(sent[1]["t"], "Inbox");
                }
            }
            let now = if arrives {
                let group = json!({"n": "Work", "i": null, "c": null, "pos": "A"});
                let mut changes = vec![("pin:g:work", group)];
                if replaced {
                    pin["t"] = json!("Remote");
                    changes.push((KEY, pin));
                }
                folder.inject_at("p:x", "BBBB", NOW + 60_000, changes);
                deadline - 1
            } else {
                deadline
            };
            for _ in 0..3 {
                cycle(now);
            }
            let sent = writes();
            let last = sent.last().unwrap();
            let expected = if replaced { "Remote" } else { "Inbox" };
            assert_eq!(last["t"], expected, "{sent:?}");
            assert_eq!(last["g"], if arrives { json!("work") } else { Value::Null });
            assert_eq!(
                sent.len(),
                2 + usize::from(valid && !arrives) + usize::from(replaced),
                "{sent:?}"
            );
            let repaired = last["pos"].as_str().unwrap();
            assert_eq!(
                state::sync_engine::assign_positions(&[Some(repaired)]),
                [repaired]
            );
        }
    }
}
