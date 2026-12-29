use std::collections::HashSet;
use std::time::{Duration, Instant};

use ardia_state::TabId;
use ardia_state::model::ChallengeSolver;
use serde_json::{Value, json};

use crate::control_scope::PerScope;
use crate::coordinator::AppCoordinator;

static RUNNING: PerScope<HashSet<TabId>> = PerScope::new();

async fn look(c: &AppCoordinator, tab: &TabId) -> super::challenge::Found {
    let until = Instant::now() + super::challenge::BUDGET;
    super::challenge::look_with(c, tab, until, &|| true).await
}

pub fn start(c: &AppCoordinator, tab: &TabId) {
    if c.store().snapshot().settings.challenge_solver != ChallengeSolver::Auto {
        return;
    }
    let fresh = RUNNING.with(|running| running.insert(tab.clone()));
    if !fresh {
        return;
    }
    let weak = c.weak();
    let tab = tab.clone();
    c.spawn(async move {
        for _ in 0..3 {
            let Some(c) = weak.upgrade() else {
                break;
            };
            let found = look(&c, &tab).await;
            if found.state() == Some("solved") || !found.present() {
                break;
            }
            let Some(target) = super::tab_engine::engine_tab(&c, &tab) else {
                break;
            };
            let Some(engine) = c.engine() else {
                break;
            };
            let snapshot = engine
                .call_service(
                    "ac_cli_snapshot",
                    &target.profile,
                    &json!({ "tab": target.chrome_tab }).to_string(),
                )
                .await;
            let Ok(snapshot) = snapshot else {
                break;
            };
            let Some(reference) = checkbox_ref(&snapshot) else {
                break;
            };
            let click = json!({ "tab": target.chrome_tab, "ref": reference }).to_string();
            let _ = engine
                .call_service("ac_cli_click", &target.profile, &click)
                .await;
            drop(c);
            let _ =
                crate::counted::sleep_under("challenge-auto-round", Duration::from_millis(1500))
                    .await;
        }
        if let Some(c) = weak.upgrade() {
            if c.handoff_held(&tab) || !c.hand_off_after_auto(&tab) {
                ardia_telemetry::counts::count("challenge_auto_handoff_skipped");
            } else {
                ardia_telemetry::counts::count("challenge_auto_handoff");
            }
        }
        RUNNING.with(|running| running.remove(&tab));
    });
}

fn checkbox_ref(snapshot: &Value) -> Option<String> {
    snapshot
        .get("refs")
        .and_then(Value::as_array)?
        .iter()
        .find(|row| row.get("role").and_then(Value::as_str) == Some("checkbox"))
        .and_then(|row| row.get("ref").and_then(Value::as_str))
        .map(str::to_owned)
}
