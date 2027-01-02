use super::*;
use crate::settings::SettingsPatch;

fn pair(kind: WindowKind) -> (BrowserStore, WindowId, Vec<TabId>) {
    let store = BrowserStore::in_memory(BrowserState::default(), IdGen::with_launch("pair"));
    let (window, tabs) = window_with(&store, kind, &["https://a.test/", "https://b.test/"]);
    (store, window, tabs)
}

fn interval(minutes: Option<f64>) -> Action {
    Action::UpdateSettings {
        patch: SettingsPatch::new().set("cleanUpInactiveTabsAfterMinutes", minutes),
        from_sync: false,
    }
}

#[test]
fn unrepresentable_deadlines_leave_the_periodic_recheck_in_place() {
    let (store, window, _) = pair(WindowKind::Main);
    for minutes in [Some(2e14), None, Some(60.0), Some(2e14)] {
        store.dispatch_at(interval(minutes), T0).unwrap();
        let s = store.snapshot();
        let now = T0 + HOUR;
        let expected = minutes.map(|m| if m == 60.0 { now } else { now + RECHECK_MS });
        assert_eq!(next_auto_clean_up_at(&s, now, None), expected);
        if let Some(after) = inactive_for(&s) {
            assert_eq!(
                next_clean_up_at(&s, &window, after, None, None),
                T0.checked_add(after)
            );
            assert_eq!(
                window_sweep(&s, &window, after, now).is_empty(),
                after > HOUR
            );
            assert_eq!(
                next_auto_clean_up_at(&s, now, Some(now)),
                Some(now + RECHECK_MS)
            );
        }
    }
}

#[test]
fn sweep_and_deadline_agree_through_short_runs_of_clock_pin_and_selection_changes() {
    use crate::model::TabPin;

    let (store, window, tabs) = pair(WindowKind::Main);
    let initial = store.snapshot();
    let tab = &tabs[0];
    for run in 0..5usize.pow(4) {
        let store = BrowserStore::in_memory((*initial).clone(), IdGen::with_launch("run"));
        let act = |action, at| store.dispatch_at(action, at).unwrap();
        let mut pinned = false;
        let mut selected = false;
        let mut active_at = T0;
        let mut left_at = T0;
        let mut now = T0 + HOUR - 1;
        let mut after = HOUR;
        act(interval(Some(60.0)), now);
        let mut steps = run;
        for _ in 0..4 {
            match steps % 5 {
                0 => now += 1,
                1 => now -= HOUR,
                2 => {
                    pinned = !pinned;
                    act(
                        Action::SetPin {
                            tab: tab.clone(),
                            pin: pinned.then_some(TabPin::Row),
                        },
                        now,
                    );
                }
                3 => {
                    selected = !selected;
                    let target = if selected {
                        active_at = now;
                        tab
                    } else {
                        left_at = now;
                        &tabs[1]
                    };
                    act(
                        Action::ActivateTab {
                            tab: target.clone(),
                        },
                        now,
                    );
                }
                _ => {
                    after = if after == HOUR { HOUR / 2 } else { HOUR };
                    act(interval(Some(after as f64 / 60_000.0)), now);
                }
            }
            steps /= 5;
            let s = store.snapshot();
            assert_eq!(inactive_for(&s), Some(after));
            assert_eq!(s.tabs[tab].last_active_at, active_at, "run {run}");
            let due = !selected && !pinned && now >= active_at.max(left_at) + after;
            let sweep = window_sweep(&s, &window, after, now);
            assert_eq!(sweep.contains(tab), due, "run {run}");
            let first = next_clean_up_at(&s, &window, after, None, None);
            assert_eq!(
                first.is_some_and(|at| at <= now),
                !sweep.is_empty(),
                "run {run}"
            );
        }
    }
}

#[test]
fn restore_and_pruning_observe_their_own_cutoffs_after_clock_changes() {
    use crate::closed::PURGED_AFTER_MS;

    for kind in [WindowKind::Main, WindowKind::Incognito] {
        let (store, window, tabs) = pair(kind);
        let act = |action, at| store.dispatch_at(action, at).unwrap();
        let closed_at = T0 + 2 * HOUR;
        act(
            Action::CleanUpTabs {
                tabs: vec![tabs[0].clone()],
            },
            closed_at,
        );
        let s = store.snapshot();
        let entry = &s.cleaned_tabs_for(window.as_str())[0];
        let private = kind == WindowKind::Incognito;
        for now in [
            Millis::MIN,
            closed_at - HOUR,
            closed_at + PURGED_AFTER_MS - 1,
            closed_at + PURGED_AFTER_MS,
        ] {
            let mut loaded = (*s.closed).clone();
            loaded.purge_week_old(now);
            let mut appended = (*s.closed).clone();
            appended.push_cleaned_batch(private.then_some(&window), vec![], now);
            assert_eq!(
                loaded.cleaned_for(&window, private),
                appended.cleaned_for(&window, private)
            );
            assert_eq!(
                loaded.cleaned_for(&window, private).is_empty(),
                now >= closed_at + PURGED_AFTER_MS
            );
        }
        assert_eq!(
            hidden_cleaned_room(&s, &window, Millis::MIN),
            MAX_CLEANED - 1
        );
        let restored_at = closed_at - HOUR;
        act(
            Action::RestoreClosed {
                id: entry.id.clone(),
                window: Some(window.clone()),
            },
            restored_at,
        );
        let restored = store.snapshot();
        assert!(restored.cleaned_tabs_for(window.as_str()).is_empty());
        let tab = restored.active_tab(window.as_str()).unwrap();
        assert_eq!(tab.url, entry.tab.url);
        assert_eq!(tab.last_active_at, restored_at);
        let left_at = restored_at + 10;
        act(
            Action::ActivateTab {
                tab: tabs[1].clone(),
            },
            left_at,
        );
        let s = store.snapshot();
        for elapsed in [-HOUR, HOUR - 1, HOUR] {
            assert_eq!(
                window_sweep(&s, &window, HOUR, left_at + elapsed).contains(&tab.id),
                elapsed == HOUR
            );
        }
    }
}

#[test]
fn the_clock_limits_do_not_reverse_the_sweep_or_recheck() {
    let (store, window, _) = pair(WindowKind::Main);
    store.dispatch_at(interval(Some(60.0)), T0).unwrap();
    let s = store.snapshot();
    assert!(window_sweep(&s, &window, HOUR, Millis::MIN).is_empty());
    assert_eq!(
        next_auto_clean_up_at(&s, Millis::MAX, Some(Millis::MAX)),
        Some(Millis::MAX)
    );
}

#[test]
fn a_positive_interval_cannot_expire_before_its_first_whole_tick() {
    let (store, window, tabs) = pair(WindowKind::Main);
    for (minutes, ticks) in [(0.00001, 1), (0.000025, 2), (0.0001, 6)] {
        store.dispatch_at(interval(Some(minutes)), T0).unwrap();
        let s = store.snapshot();
        assert_eq!(inactive_for(&s), Some(ticks));
        assert_eq!(crate::clean_up::inactive_after_ms(&s), ticks);
        assert_eq!(next_auto_clean_up_at(&s, T0, None), Some(T0 + ticks));
        assert!(window_sweep(&s, &window, ticks, T0 + ticks - 1).is_empty());
        assert!(window_sweep(&s, &window, ticks, T0 + ticks).contains(&tabs[0]));
    }
}
