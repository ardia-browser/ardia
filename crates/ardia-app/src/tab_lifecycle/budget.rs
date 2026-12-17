use std::cmp::Reverse;
use std::collections::HashMap;

use ardia_state::TabId;
use ardia_state::model::Millis;
use ardia_state::settings::{MemorySaverMode, Settings};
use serde_json::Value;

use crate::system_state::{MemoryPressure, SystemState};

use super::{SleepPlan, SleepRules, TabSleepFacts, sleep_veto, tabs_to_sleep};

const GIB: u64 = 1 << 30;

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
    fn reclaimable(&self) -> u64 {
        if self.kept {
            0
        } else {
            self.bytes_left / self.tabs_left.max(1)
        }
    }

    fn release_one(&mut self) -> u64 {
        let freed = self.reclaimable();
        self.bytes_left -= freed;
        self.tabs_left = self.tabs_left.saturating_sub(1);
        freed
    }
}

pub fn tabs_to_sleep_within(
    awake: &[TabSleepFacts],
    memory: &TabMemory,
    excess: u64,
    floor: usize,
    now: Millis,
    rules: &SleepRules,
) -> (SleepPlan, HashMap<TabId, u64>) {
    let count = tabs_to_sleep(awake, now, rules).sleep.len();
    let mut processes: HashMap<i64, SharedProcess> = HashMap::new();
    let mut plan = SleepPlan::default();
    let mut eligible = Vec::new();
    for tab in awake {
        let veto = sleep_veto(tab, now, rules);
        if let Some(process) = memory.get(&tab.id) {
            let shared = processes.entry(process.pid).or_default();
            shared.bytes_left = shared.bytes_left.max(process.bytes);
            shared.tabs_left += 1;
            shared.kept |= veto.is_some();
        }
        match veto {
            Some(veto) => plan.vetoed.push((tab.id.clone(), veto)),
            None => eligible.push(tab),
        }
    }
    let mut ranked: Vec<(u64, &TabSleepFacts)> = eligible
        .into_iter()
        .map(|tab| {
            let reclaimable = memory
                .get(&tab.id)
                .and_then(|process| processes.get(&process.pid))
                .map_or(0, SharedProcess::reclaimable);
            (reclaimable, tab)
        })
        .collect();
    ranked.sort_by(|(a_bytes, a), (b_bytes, b)| {
        (
            Reverse(a_bytes),
            a.last_seen_at,
            a.switches,
            a.reopened_soon,
            a.id.as_str(),
        )
            .cmp(&(
                Reverse(b_bytes),
                b.last_seen_at,
                b.switches,
                b.reopened_soon,
                b.id.as_str(),
            ))
    });
    let room = awake.len().saturating_sub(floor);
    let mut left = excess;
    let mut freed = HashMap::new();
    for (reclaimable, tab) in ranked {
        let wanted = plan.sleep.len() < count || (left > 0 && reclaimable > 0);
        if !wanted || plan.sleep.len() >= room {
            break;
        }
        let bytes = memory
            .get(&tab.id)
            .and_then(|process| processes.get_mut(&process.pid))
            .map_or(0, SharedProcess::release_one);
        left = left.saturating_sub(bytes);
        freed.insert(tab.id.clone(), bytes);
        plan.sleep.push(tab.id.clone());
    }
    (plan, freed)
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;
    use crate::tab_lifecycle::{FREQUENT_SWITCHES, MINUTE_MS, SleepVeto};

    const MIB: u64 = 1 << 20;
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

    fn plan(
        awake: &[TabSleepFacts],
        memory: &TabMemory,
        excess_mib: u64,
        floor: usize,
        tabs: usize,
    ) -> (SleepPlan, HashMap<TabId, u64>) {
        tabs_to_sleep_within(awake, memory, excess_mib * MIB, floor, NOW, &rules(tabs))
    }

    fn ids(plan: &SleepPlan) -> Vec<&str> {
        plan.sleep.iter().map(TabId::as_str).collect()
    }

    #[test]
    fn the_biggest_renderer_sleeps_first_and_the_sweep_stops_once_the_excess_is_freed() {
        let mut awake = vec![idle("heavy", 60)];
        let mut rows = vec![("heavy", 1, 900)];
        let names: Vec<String> = (0..10).map(|i| format!("light-{i}")).collect();
        for (index, name) in names.iter().enumerate() {
            awake.push(idle(name, 600));
            rows.push((name.as_str(), 10 + index as i64, 20));
        }
        let (slept, freed) = plan(&awake, &memory(&rows), 300, 4, 20);
        assert_eq!(ids(&slept), ["heavy"]);
        assert_eq!(freed[&TabId::new("heavy")], 900 * MIB);
        let even: Vec<_> = (0..5).map(|i| idle(&format!("tab-{i}"), 100 + i)).collect();
        let rows: Vec<_> = (0..5)
            .map(|i| (even[i].id.as_str(), i as i64 + 1, 500))
            .collect();
        let (slept, _) = plan(&even, &memory(&rows), 1300, 0, 20);
        assert_eq!(ids(&slept), ["tab-4", "tab-3", "tab-2"]);
        assert!(plan(&even, &memory(&rows), 0, 0, 20).0.sleep.is_empty());
        let awake = [idle("big", 30), idle("small", 24 * 60)];
        let rows = memory(&[("big", 1, 1000), ("small", 2, 100)]);
        assert_eq!(ids(&plan(&awake, &rows, 59, 0, 20).0), ["big"]);
    }

    #[test]
    fn tabs_sharing_a_process_count_it_once_and_a_kept_sibling_frees_nothing() {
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
        assert_eq!(ids(&plan(&shared, &rows, 150, 0, 20).0), ["sole"]);
        assert_eq!(ids(&plan(&shared, &rows, 350, 0, 20).0), ["sole", "a"]);
        for keep in [
            |t: &mut TabSleepFacts| t.shown = true,
            |t: &mut TabSleepFacts| t.audible = true,
        ] {
            let mut kept = idle("kept", 100);
            keep(&mut kept);
            let awake = vec![kept, idle("sibling", 500), idle("sole", 100)];
            let rows = memory(&[("kept", 9, 800), ("sibling", 9, 800), ("sole", 8, 300)]);
            assert_eq!(ids(&plan(&awake, &rows, 200, 0, 20).0), ["sole"]);
            assert_eq!(ids(&plan(&awake, &rows, 500, 0, 20).0), ["sole"]);
            assert_eq!(ids(&plan(&awake, &rows, 500, 0, 1).0), ["sole", "sibling"]);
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
    fn every_veto_keeps_a_heavy_tab_awake_and_is_reported() {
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
        let (slept, _) = plan(&awake, &memory(&rows), 1 << 20, 0, 20);
        assert_eq!(ids(&slept), ["plain"]);
        assert_eq!(slept.vetoed.len(), awake.len() - 1);
        assert!(
            slept
                .vetoed
                .contains(&(TabId::new("loading"), SleepVeto::Loading))
        );
    }

    #[test]
    fn over_budget_the_count_victims_come_from_the_heaviest_tabs_first_and_the_floor_stays_awake() {
        let mut awake: Vec<_> = (0..7).map(|i| idle(&format!("recent-{i}"), 5)).collect();
        awake.push(idle("heavy", 100));
        awake.extend((0..4).map(|i| idle(&format!("small-{i}"), 600 + i)));
        let mut rows: Vec<_> = (0..7)
            .map(|i| (awake[i].id.as_str(), i as i64 + 1, 200))
            .collect();
        rows.push(("heavy", 20, 1000));
        rows.extend((8..12).map(|i| (awake[i].id.as_str(), i as i64 + 30, 80)));
        let (slept, _) = plan(&awake, &memory(&rows), 569, 6, 8);
        assert_eq!(ids(&slept), ["heavy", "small-3", "small-2", "small-1"]);
        let awake: Vec<_> = (0..8).map(|i| idle(&format!("tab-{i}"), 100 + i)).collect();
        let rows: Vec<_> = (0..8)
            .map(|i| {
                (
                    awake[i].id.as_str(),
                    i as i64 + 1,
                    if i == 4 { 900 } else { 100 },
                )
            })
            .collect();
        let (slept, _) = plan(&awake, &memory(&rows), 1, 3, 3);
        assert_eq!(ids(&slept), ["tab-4", "tab-7", "tab-6", "tab-5", "tab-3"]);
        let rows: Vec<_> = (0..8)
            .map(|i| (awake[i].id.as_str(), i as i64 + 1, 100 + 100 * i as u64))
            .collect();
        let (slept, _) = plan(&awake, &memory(&rows), 1 << 20, 3, 6);
        assert_eq!(ids(&slept), ["tab-7", "tab-6", "tab-5", "tab-4", "tab-3"]);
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
        let (slept, _) = plan(&awake, &memory, 16 << 10, 12, 400);
        awake.reverse();
        assert_eq!(
            plan(&awake, &memory, 16 << 10, 12, 400).0.sleep,
            slept.sleep
        );
        let unique: HashSet<_> = slept.sleep.iter().collect();
        assert_eq!(unique.len(), slept.sleep.len());
        assert!(!slept.sleep.is_empty() && slept.sleep.len() <= 400 - 12);
    }
}
