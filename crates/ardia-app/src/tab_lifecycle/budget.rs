use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};

use ardia_state::TabId;
use ardia_state::model::Millis;
use ardia_state::settings::{MemorySaverMode, Settings};
use serde_json::Value;

use crate::system_state::{MemoryPressure, SystemState};

use super::{MINUTE_MS, SleepPlan, SleepRules, TabSleepFacts, sleep_veto, tabs_to_sleep};

const GIB: u64 = 1 << 30;
const MIB: u64 = 1 << 20;
const IDLE_WEIGHT_MINUTES: u128 = 24 * 60;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TabProcess {
    pub pid: i64,
    pub bytes: u64,
}

pub type TabMemory = HashMap<TabId, TabProcess>;

pub fn memory_budget(settings: &Settings, system: &SystemState) -> Option<u64> {
    if !settings.memory_saver || system.physical_memory == 0 {
        return None;
    }
    let (divisor, least, most) = match settings.memory_saver_mode {
        MemorySaverMode::Moderate => (4, 2 * GIB, 24 * GIB),
        MemorySaverMode::Balanced => (6, 3 * GIB / 2, 16 * GIB),
        MemorySaverMode::Maximum => (10, GIB, 8 * GIB),
    };
    let budget = (system.physical_memory / divisor).clamp(least, most);
    Some(match system.memory_pressure {
        MemoryPressure::Normal => budget,
        MemoryPressure::Warning => budget / 4 * 3,
        MemoryPressure::Critical => budget / 2,
    })
}

pub fn tab_memory(tasks: &Value, sessions: &HashMap<i64, TabId>) -> TabMemory {
    let rows = tasks
        .get("tasks")
        .and_then(Value::as_array)
        .or_else(|| tasks.as_array());
    let mut process_bytes: HashMap<i64, u64> = HashMap::new();
    let mut tab_pids: HashMap<TabId, i64> = HashMap::new();
    for task in rows.into_iter().flatten() {
        let Some(pid) = task["pid"].as_i64().filter(|pid| *pid > 0) else {
            continue;
        };
        let bytes = task["memory"]
            .as_f64()
            .filter(|bytes| bytes.is_finite() && *bytes > 0.0)
            .map_or(0, |bytes| bytes as u64);
        let most = process_bytes.entry(pid).or_default();
        *most = (*most).max(bytes);
        for id in task["tabIds"].as_array().into_iter().flatten() {
            if let Some(tab) = id.as_i64().and_then(|id| sessions.get(&id)) {
                tab_pids.entry(tab.clone()).or_insert(pid);
            }
        }
    }
    tab_pids
        .into_iter()
        .map(|(tab, pid)| {
            let bytes = process_bytes[&pid];
            (tab, TabProcess { pid, bytes })
        })
        .collect()
}

#[derive(Default)]
struct SharedProcess {
    bytes_left: u64,
    tabs_left: u64,
    kept: bool,
}

impl SharedProcess {
    fn share(&self) -> u64 {
        self.bytes_left / self.tabs_left.max(1)
    }

    fn release_one(&mut self) -> u64 {
        let freed = if self.kept { 0 } else { self.share() };
        self.bytes_left -= freed;
        self.tabs_left = self.tabs_left.saturating_sub(1);
        freed
    }
}

pub fn tabs_to_sleep_within(
    awake: &[TabSleepFacts],
    memory: &TabMemory,
    budget: u64,
    floor: usize,
    now: Millis,
    rules: &SleepRules,
) -> SleepPlan {
    let mut plan = tabs_to_sleep(awake, now, rules);
    let mut processes: HashMap<i64, SharedProcess> = HashMap::new();
    for tab in awake {
        if let Some(process) = memory.get(&tab.id) {
            let shared = processes.entry(process.pid).or_default();
            shared.bytes_left = shared.bytes_left.max(process.bytes);
            shared.tabs_left += 1;
            shared.kept |= sleep_veto(tab, now, rules).is_some();
        }
    }
    let mut live: u64 = processes.values().map(|process| process.bytes_left).sum();
    let release = |tab: &TabId, processes: &mut HashMap<i64, SharedProcess>| {
        memory
            .get(tab)
            .and_then(|process| processes.get_mut(&process.pid))
            .map_or(0, SharedProcess::release_one)
    };
    for tab in &plan.sleep {
        live -= release(tab, &mut processes);
    }
    let counted: HashSet<&TabId> = plan.sleep.iter().collect();
    let room = awake.len().saturating_sub(floor + counted.len());
    let mut ranked: Vec<(bool, u128, &TabSleepFacts)> = awake
        .iter()
        .filter(|tab| !counted.contains(&tab.id) && sleep_veto(tab, now, rules).is_none())
        .filter_map(|tab| {
            let shared = processes.get(&memory.get(&tab.id)?.pid)?;
            let share = shared.share();
            let idle_minutes = ((now - tab.last_seen_at).max(0) / MINUTE_MS) as u128;
            let weight = u128::from(share / MIB) * (60 + idle_minutes.min(IDLE_WEIGHT_MINUTES))
                / (1 + u128::from(tab.switches));
            (share > 0).then_some((shared.kept, weight, tab))
        })
        .collect();
    ranked.sort_by(|(a_kept, a_weight, a), (b_kept, b_weight, b)| {
        (
            a_kept,
            Reverse(a_weight),
            a.reopened_soon,
            a.last_seen_at,
            a.id.as_str(),
        )
            .cmp(&(
                b_kept,
                Reverse(b_weight),
                b.reopened_soon,
                b.last_seen_at,
                b.id.as_str(),
            ))
    });
    let mut victims = Vec::new();
    for (_, _, tab) in ranked {
        if live <= budget || victims.len() >= room {
            break;
        }
        live -= release(&tab.id, &mut processes);
        victims.push(tab.id.clone());
    }
    drop(counted);
    victims.append(&mut plan.sleep);
    plan.sleep = victims;
    plan
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tab_lifecycle::FREQUENT_SWITCHES;

    const NOW: Millis = 10_000 * MINUTE_MS;

    type Keep = fn(&mut TabSleepFacts);

    fn rules(tabs: usize) -> SleepRules {
        SleepRules {
            tabs,
            hidden_ms: 20 * MINUTE_MS,
            pressure: MemoryPressure::Normal,
            per_tick: 4,
            every_ms: MINUTE_MS,
        }
    }

    fn idle(id: &str, minutes: Millis) -> TabSleepFacts {
        TabSleepFacts {
            id: TabId::new(id),
            sleepable: true,
            shown: false,
            cli_session: false,
            last_seen_at: NOW - minutes * MINUTE_MS,
            switches: 0,
            audible: false,
            last_audible_at: 0,
            call: false,
            picture_in_picture: false,
            loading: false,
            ask_again_at: 0,
            reopened_soon: false,
        }
    }

    fn memory(rows: &[(&str, i64, u64)]) -> TabMemory {
        rows.iter()
            .map(|(id, pid, mib)| {
                (
                    TabId::new(id),
                    TabProcess {
                        pid: *pid,
                        bytes: mib * MIB,
                    },
                )
            })
            .collect()
    }

    fn ids(plan: &SleepPlan) -> Vec<&str> {
        plan.sleep.iter().map(TabId::as_str).collect()
    }

    #[test]
    fn a_heavy_idle_tab_sleeps_before_light_ones_and_the_sweep_stops_once_back_within_budget() {
        let mut awake = vec![idle("heavy", 60)];
        let mut rows = vec![("heavy", 1, 900)];
        let names: Vec<String> = (0..10).map(|i| format!("light-{i}")).collect();
        for (index, name) in names.iter().enumerate() {
            awake.push(idle(name, 600));
            rows.push((name.as_str(), 10 + index as i64, 20));
        }
        let plan = tabs_to_sleep_within(&awake, &memory(&rows), 800 * MIB, 4, NOW, &rules(20));
        assert_eq!(ids(&plan), ["heavy"]);
        let even: Vec<_> = (0..5).map(|i| idle(&format!("tab-{i}"), 100 + i)).collect();
        let rows: Vec<_> = (0..5)
            .map(|i| (even[i].id.as_str(), i as i64 + 1, 500))
            .collect();
        let plan = tabs_to_sleep_within(&even, &memory(&rows), 1200 * MIB, 0, NOW, &rules(20));
        assert_eq!(ids(&plan), ["tab-4", "tab-3", "tab-2"]);
        assert!(
            tabs_to_sleep_within(&even, &memory(&rows), 2500 * MIB, 0, NOW, &rules(20))
                .sleep
                .is_empty()
        );
    }

    #[test]
    fn tabs_sharing_a_process_count_it_once_and_a_kept_sibling_ranks_below_a_sole_renderer() {
        let shared: Vec<_> = ["a", "b", "c", "d", "sole"]
            .iter()
            .map(|id| idle(id, 100))
            .collect();
        let rows = memory(&[
            ("a", 7, 400),
            ("b", 7, 400),
            ("c", 7, 400),
            ("d", 7, 400),
            ("sole", 8, 300),
        ]);
        assert!(
            tabs_to_sleep_within(&shared, &rows, 700 * MIB, 0, NOW, &rules(20))
                .sleep
                .is_empty()
        );
        for keep in [
            |t: &mut TabSleepFacts| t.shown = true,
            |t: &mut TabSleepFacts| t.audible = true,
        ] {
            let mut kept = idle("kept", 100);
            keep(&mut kept);
            let awake = vec![kept, idle("sibling", 500), idle("sole", 100)];
            let rows = memory(&[("kept", 9, 800), ("sibling", 9, 800), ("sole", 8, 300)]);
            let plan = tabs_to_sleep_within(&awake, &rows, 900 * MIB, 0, NOW, &rules(20));
            assert_eq!(ids(&plan), ["sole"]);
            let plan = tabs_to_sleep_within(&awake, &rows, 700 * MIB, 0, NOW, &rules(20));
            assert_eq!(ids(&plan), ["sole", "sibling"]);
        }
    }

    #[test]
    fn the_budget_scales_with_mode_memory_and_pressure() {
        let mut settings = Settings::default();
        let system = |gib: u64, memory_pressure| SystemState {
            physical_memory: gib << 30,
            memory_pressure,
            ..SystemState::default()
        };
        let budget = |settings: &Settings, gib, pressure| {
            memory_budget(settings, &system(gib, pressure)).unwrap()
        };
        let mut by_mode = Vec::new();
        for mode in [
            MemorySaverMode::Moderate,
            MemorySaverMode::Balanced,
            MemorySaverMode::Maximum,
        ] {
            settings.memory_saver_mode = mode;
            let normal = budget(&settings, 16, MemoryPressure::Normal);
            assert!(normal > budget(&settings, 16, MemoryPressure::Warning));
            assert!(
                budget(&settings, 16, MemoryPressure::Warning)
                    > budget(&settings, 16, MemoryPressure::Critical)
            );
            assert!(budget(&settings, 8, MemoryPressure::Normal) <= normal);
            assert!(budget(&settings, 128, MemoryPressure::Normal) > normal);
            by_mode.push((budget(&settings, 8, MemoryPressure::Normal), normal));
        }
        assert!(
            by_mode
                .windows(2)
                .all(|pair| pair[0].1 > pair[1].1 && pair[0].0 > pair[1].0)
        );
        assert_eq!(by_mode[1].0, 3 * GIB / 2);
        assert_eq!(budget(&settings, 1024, MemoryPressure::Normal), 8 * GIB);
        assert!(memory_budget(&settings, &SystemState::default()).is_none());
        settings.memory_saver = false;
        assert!(memory_budget(&settings, &system(16, MemoryPressure::Normal)).is_none());
    }

    #[test]
    fn every_veto_keeps_a_heavy_tab_awake() {
        let kept: [(&str, Keep); 11] = [
            ("not-sleepable", |t| t.sleepable = false),
            ("shown", |t| t.shown = true),
            ("cli", |t| t.cli_session = true),
            ("call", |t| t.call = true),
            ("pip", |t| t.picture_in_picture = true),
            ("audible", |t| t.audible = true),
            ("recently-audible", |t| t.last_audible_at = NOW - 1),
            ("frequent", |t| {
                t.switches = FREQUENT_SWITCHES;
                t.last_seen_at = NOW - 60 * MINUTE_MS;
            }),
            ("reopened", |t| t.reopened_soon = true),
            ("recently-seen", |t| t.last_seen_at = NOW - MINUTE_MS),
            ("kept-recently", |t| t.ask_again_at = NOW + 1),
        ];
        let mut awake = vec![idle("plain", 100)];
        let mut rows = vec![("plain", 1, 10)];
        for (index, (id, veto)) in kept.iter().enumerate() {
            let mut tab = idle(id, 100);
            veto(&mut tab);
            assert!(sleep_veto(&tab, NOW, &rules(20)).is_some(), "{id}");
            awake.push(tab);
            rows.push((id, index as i64 + 2, 2048));
        }
        let mut loading = idle("loading", 100);
        loading.loading = true;
        awake.push(loading);
        rows.push(("loading", 99, 2048));
        let plan = tabs_to_sleep_within(&awake, &memory(&rows), MIB, 0, NOW, &rules(20));
        assert_eq!(ids(&plan), ["plain"]);
    }

    #[test]
    fn budget_victims_join_the_count_plan_once_and_leave_the_floor_awake() {
        let awake: Vec<_> = (0..8).map(|i| idle(&format!("tab-{i}"), 100 + i)).collect();
        let rows: Vec<_> = (0..8)
            .map(|i| (awake[i].id.as_str(), i as i64 + 1, 100 + 100 * i as u64))
            .collect();
        let plan = tabs_to_sleep_within(&awake, &memory(&rows), MIB, 3, NOW, &rules(6));
        assert_eq!(ids(&plan), ["tab-5", "tab-4", "tab-3", "tab-7", "tab-6"]);
    }

    #[test]
    fn four_hundred_tabs_across_shared_renderers_plan_the_same_way_in_any_order() {
        let mut awake: Vec<_> = (0..400)
            .map(|i| idle(&format!("p{}-tab-{i}", i % 3), 30 + (i * 7) % 500))
            .collect();
        for tab in awake.iter_mut().step_by(9) {
            tab.shown = true;
        }
        let rows: Vec<_> = (0..400)
            .map(|i| {
                (
                    awake[i].id.as_str().to_owned(),
                    (i / 3) as i64 + 1,
                    50 + (i as u64 / 3 * 37) % 900,
                )
            })
            .collect();
        let rows: Vec<_> = rows
            .iter()
            .map(|(id, pid, mib)| (id.as_str(), *pid, *mib))
            .collect();
        let memory = memory(&rows);
        let plan = tabs_to_sleep_within(&awake, &memory, 16 * GIB, 12, NOW, &rules(400));
        awake.reverse();
        assert_eq!(
            tabs_to_sleep_within(&awake, &memory, 16 * GIB, 12, NOW, &rules(400)).sleep,
            plan.sleep
        );
        let unique: HashSet<_> = plan.sleep.iter().collect();
        assert_eq!(unique.len(), plan.sleep.len());
        assert!(!plan.sleep.is_empty() && plan.sleep.len() <= 400 - 12);
    }
}
