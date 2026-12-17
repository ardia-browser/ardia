use ardia_state::actions::Action;
use ardia_state::ids::{IdGen, TabId, WindowId};
use ardia_state::model::TabPage;
use ardia_state::persistence::session::{LoadOptions, session_from_doc};
use ardia_state::state::BrowserState;
use serde_json::{Value, json};
use std::hint::black_box;
use std::sync::Arc;
use std::time::Instant;

fn tab(id: &str, window: &str, url: String, title: String, page: Option<&str>) -> Value {
    let mut row = json!({
        "id": id, "windowId": window, "profileId": "default", "url": url, "title": title,
        "favicon": null, "pinned": false, "muted": false, "zoom": 1, "customTitle": null,
        "customIcon": null, "pinnedUrl": null, "openerId": null, "createdAt": 1, "lastActiveAt": 1,
    });
    if let Some(kind) = page {
        row["page"] = json!({ "kind": kind });
    }
    row
}

fn bench_session(count: usize, asleep: usize) -> BrowserState {
    let origin = "http://127.0.0.1:9";
    let mut tabs = vec![tab(
        "t-seed",
        "w-bench",
        format!("{origin}/0"),
        "Destination".into(),
        None,
    )];
    let ids: Vec<String> = (1..=count).map(|i| format!("page-{i}")).collect();
    for (i, id) in ids.iter().enumerate() {
        let kind = if i < count - asleep { "idle" } else { "asleep" };
        tabs.push(tab(
            id,
            "source",
            format!("{origin}/{}", i + 1),
            format!("Source {}", i + 1),
            Some(kind),
        ));
    }
    let window = |id: &str, tab_ids: Value, active: &str, frame: [i32; 4]| {
        json!({ "id": id, "profileId": "default", "incognito": false, "tabIds": tab_ids,
            "activeTabIds": { "default": active }, "sidebarOpen": true, "frame": frame, "createdAt": 1 })
    };
    let doc = json!({
        "version": 2,
        "profiles": { "default": { "id": "default", "name": "Personal", "color": "plum", "icon": null, "createdAt": 0 } },
        "profileOrder": ["default"],
        "orphanedProfileData": [],
        "settings": { "searchSuggestions": false, "warnBeforeClosingLastTab": false, "warnBeforeClosingWindow": false,
            "onboardingCompleted": true, "restoreSession": true, "restoreTabsUnloaded": false, "warnBeforeQuitting": false,
            "shareTabsAcrossWindows": false, "sleepUnusedTabsAfter": "never", "appearance": "light", "cliControl": true },
        "windows": [
            window("w-bench", json!(["t-seed"]), "t-seed", [80, 80, 980, 660]),
            window("source", json!(ids), "page-1", [120, 120, 980, 660]),
        ],
        "windowOrder": ["w-bench", "source"],
        "focusedWindowId": "w-bench",
        "tabs": tabs,
        "groups": [], "splits": [], "closedTabs": [], "closedWindows": [],
    });
    let Value::Object(doc) = doc else {
        unreachable!()
    };
    let (data, _) = session_from_doc(doc, LoadOptions::default());
    let (mut state, _) = BrowserState::hydrate(data, crate::common::T0);
    let tabs = Arc::make_mut(&mut state.tabs);
    for (id, t) in tabs.iter_mut() {
        if !t.page.is_asleep() || id.as_str() == "t-seed" {
            Arc::make_mut(t).page = TabPage::LOADED;
        }
    }
    state
}

fn median(v: &mut [f64]) -> f64 {
    v.sort_by(f64::total_cmp);
    v[v.len() / 2]
}

fn merge(state: &BrowserState, ids: &IdGen) -> BrowserState {
    let action = Action::MergeAllWindows {
        window: WindowId::new("w-bench"),
    };
    state.reduce(action, crate::common::T0 + 1, ids).unwrap().0
}

#[test]
fn a_benchmark_shaped_merge_keeps_selection_and_page_states() {
    let ids = IdGen::with_launch("merge");
    let state = bench_session(50, 45);
    assert_eq!(
        state.tabs.values().filter(|t| t.page.is_asleep()).count(),
        45
    );
    let next = merge(&state, &ids);
    assert_eq!(next.window_order.len(), 1);
    assert_eq!(next.windows[&WindowId::new("w-bench")].tab_ids.len(), 51);
    assert_eq!(
        next.active_tab("w-bench").map(|t| t.id.clone()),
        Some(TabId::new("t-seed"))
    );
    for (id, before) in state.tabs.iter() {
        let after = &next.tabs[id];
        assert_eq!(after.window_id, WindowId::new("w-bench"));
        assert_eq!(after.page, before.page);
        assert_eq!(after.last_active_at, before.last_active_at);
    }
}

#[test]
fn merge_reduce_scale() {
    if std::env::var_os("ARDIA_MERGE_BENCH").is_none() {
        return;
    }
    let ids = IdGen::with_launch("bench");
    for count in [10, 50, 100, 250, 500] {
        for (name, asleep) in [("mixed", count * 9 / 10), ("awake", 0)] {
            let state = bench_session(count, asleep);
            let mut samples: Vec<f64> = (0..400)
                .map(|_| {
                    let start = Instant::now();
                    black_box(merge(&state, &ids));
                    start.elapsed().as_nanos() as f64 / 1e3
                })
                .collect();
            let m = median(&mut samples);
            let mut spread: Vec<f64> = samples.iter().map(|s| (s - m).abs()).collect();
            let mad = median(&mut spread);
            eprintln!("BENCH merge_reduce {count} {name}: {m:.1} us (MAD {mad:.1})");
        }
    }
}
