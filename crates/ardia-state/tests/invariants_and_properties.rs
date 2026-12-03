mod common;

use ardia_state::actions::{Action, NewTab};
use ardia_state::bookmarks::{BookmarkNode, BookmarkTree};
use ardia_state::groups::{Groups, TabGroup, depth, innermost_group_of};
use ardia_state::history::{History, HistoryEntry};
use ardia_state::ids::{BookmarkId, GroupId, IdGen, ProfileId, SplitId, TabId, WindowId};
use ardia_state::model::{Millis, Orientation};
use ardia_state::omnibox::url::{is_javascript_url, without_javascript_scheme};
use ardia_state::persistence::session::{LoadOptions, SessionData, session_from_doc};
use ardia_state::settings::SettingsPatch;
use ardia_state::splits::{SplitSlot, SplitView};
use ardia_state::state::BrowserState;
use ardia_state::sync_engine::canon::{canonical, utf16_order};
use ardia_state::sync_engine::hlc::Clock;
use ardia_state::sync_engine::order::assign_positions;
use ardia_state::sync_engine::scope::{
    LogFile, Op as SyncOp, ScopeState, SnapshotFile, SyncRecord, ingest_snapshot, raise_applied,
    restore_journal,
};
use ardia_state::tidy::{TidyScope, offers_tidy_tabs, tidied_by, tidy_plan_in, untidied_order};
use ardia_state::windows::WindowKind;
use common::check_invariants;
use indexmap::{IndexMap, IndexSet};
use proptest::prelude::*;
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

const NOW: Millis = 1_795_656_501_578;

fn reference_canonical(value: &Value) -> String {
    match value {
        Value::Null => "null".to_owned(),
        Value::Bool(b) => if *b { "true" } else { "false" }.to_owned(),
        Value::Number(n) => {
            if n.is_i64() || n.is_u64() {
                n.to_string()
            } else if let Some(f) = n.as_f64() {
                if !f.is_finite() {
                    "null".to_owned()
                } else if f.fract() == 0.0 && f.abs() < 1e21 {
                    format!("{f:.0}")
                } else {
                    let text = serde_json::Number::from_f64(f)
                        .map_or_else(|| "null".to_owned(), |v| v.to_string());
                    if let Some((m, e)) = text.split_once('e') {
                        let m = m.strip_suffix(".0").unwrap_or(m);
                        if e.starts_with('-') || e.starts_with('+') {
                            format!("{m}e{e}")
                        } else {
                            format!("{m}e+{e}")
                        }
                    } else {
                        text
                    }
                }
            } else {
                "null".to_owned()
            }
        }
        Value::String(s) => serde_json::to_string(s).unwrap(),
        Value::Array(list) => {
            let parts: Vec<String> = list.iter().map(reference_canonical).collect();
            format!("[{}]", parts.join(","))
        }
        Value::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort_by(|a, b| utf16_order(a, b));
            let parts: Vec<String> = keys
                .into_iter()
                .map(|k| {
                    format!(
                        "{}:{}",
                        serde_json::to_string(k).unwrap(),
                        reference_canonical(&map[k])
                    )
                })
                .collect();
            format!("{{{}}}", parts.join(","))
        }
    }
}

fn reference_untidied_order(
    state: &BrowserState,
    tidied: &ardia_state::tidy::Tidied,
) -> Option<Vec<TabId>> {
    let w = state.window(tidied.window.as_str())?;
    let in_window = |id: &TabId| w.tab_ids.contains(id);
    let returning: Vec<&TabId> = tidied
        .order
        .iter()
        .filter(|id| tidied.moved.contains(id) && in_window(id))
        .rev()
        .collect();
    let mut order = w.tab_ids.clone();
    let mut placed: HashSet<TabId> = HashSet::new();
    for id in returning {
        if placed.contains(id) {
            continue;
        }
        let block: Vec<TabId> = match state.split_of(id.as_str()) {
            Some(split) => split.tab_ids(),
            None => vec![id.clone()],
        };
        let at = tidied.order.iter().position(|o| o == id).unwrap_or(0);
        let before = tidied.order[at + 1..]
            .iter()
            .find(|o| in_window(o) && !block.contains(o))
            .cloned();
        let moving: Vec<TabId> = order
            .iter()
            .filter(|t| block.contains(t))
            .cloned()
            .collect();
        order.retain(|t| !block.contains(t));
        let index = before
            .and_then(|b| order.iter().position(|t| *t == b))
            .unwrap_or(order.len());
        for (offset, tab) in moving.into_iter().enumerate() {
            order.insert(index + offset, tab);
        }
        placed.extend(block);
    }
    Some(order)
}

fn arb_json_value() -> impl Strategy<Value = Value> {
    let leaf = prop_oneof![
        Just(Value::Null),
        any::<bool>().prop_map(Value::Bool),
        (-1_000_000i64..1_000_000i64).prop_map(|n| Value::Number(n.into())),
        prop::string::string_regex("[a-zA-Z0-9\"\\\\\n\r\t\x00-\x1f café🚀]{0,16}")
            .unwrap()
            .prop_map(Value::String),
    ];
    leaf.prop_recursive(3, 32, 6, |inner| {
        prop_oneof![
            prop::collection::vec(inner.clone(), 0..5).prop_map(Value::Array),
            prop::collection::vec(
                (
                    prop::string::string_regex("[a-zA-Z0-9_é🚀]{1,8}").unwrap(),
                    inner
                ),
                0..5
            )
            .prop_map(|entries| {
                let mut m = Map::new();
                for (k, v) in entries {
                    m.insert(k, v);
                }
                Value::Object(m)
            }),
        ]
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn bookmark_tree_repair_breaks_arbitrary_cycles_and_preserves_invariants(
        edges in prop::collection::vec((0usize..8, any::<bool>()), 1..10),
        corrupt_bar in any::<bool>(),
        corrupt_other_parent in any::<bool>(),
    ) {
        let template = BookmarkTree::new("default", NOW);
        let bar = template.bar();
        let other = template.other();
        let ids: Vec<BookmarkId> = (0..edges.len())
            .map(|i| BookmarkId::new(format!("n{i}")))
            .collect();
        let all_targets: Vec<BookmarkId> = [bar.clone(), other.clone()]
            .into_iter()
            .chain(ids.iter().cloned())
            .collect();
        let mut nodes = Vec::new();
        if corrupt_bar {
            nodes.push(BookmarkNode::Url {
                id: bar.clone(),
                parent_id: other.clone(),
                title: "bad".into(),
                url: "https://bad.example".into(),
                favicon: None,
                added_at: NOW,
                sync_key: None,
            });
        }
        if corrupt_other_parent {
            nodes.push(BookmarkNode::Folder {
                id: other.clone(),
                parent_id: Some(other.clone()),
                title: "Other".into(),
                children: vec![other.clone()],
                added_at: NOW,
                sync_key: None,
            });
        }
        for (i, (parent_pick, is_folder)) in edges.iter().enumerate() {
            let parent = all_targets[*parent_pick % all_targets.len()].clone();
            let id = ids[i].clone();
            if *is_folder {
                let child = ids[(i + 1) % ids.len()].clone();
                nodes.push(BookmarkNode::Folder {
                    id,
                    parent_id: Some(parent),
                    title: format!("F{i}"),
                    children: vec![child.clone(), child],
                    added_at: NOW,
                    sync_key: None,
                });
            } else {
                nodes.push(BookmarkNode::Url {
                    id,
                    parent_id: parent,
                    title: format!("U{i}"),
                    url: format!("https://u{i}.example.com/"),
                    favicon: None,
                    added_at: NOW,
                    sync_key: None,
                });
            }
        }
        let tree = BookmarkTree::from_nodes("default", nodes, NOW);
        let bar_ok = matches!(tree.get(bar.as_str()), Some(BookmarkNode::Folder { parent_id: None, .. }));
        let other_ok = matches!(tree.get(other.as_str()), Some(BookmarkNode::Folder { parent_id: None, .. }));
        prop_assert!(bar_ok);
        prop_assert!(other_ok);
        for node in tree.nodes() {
            let mut seen = HashSet::new();
            let mut cur = Some(node.id());
            while let Some(id) = cur {
                prop_assert!(seen.insert(id.as_str()), "cycle detected at {}", id.as_str());
                cur = tree.get(id.as_str()).and_then(BookmarkNode::parent);
            }
            if let BookmarkNode::Url { url, .. } = node {
                let found = tree.find_url(url);
                let oracle = tree
                    .nodes()
                    .find(|n| matches!(n, BookmarkNode::Url { url: u, .. } if u == url));
                prop_assert_eq!(found.map(BookmarkNode::id), oracle.map(BookmarkNode::id));
            }
        }
    }

    #[test]
    fn groups_innermost_matches_reference_scan_on_arbitrary_parent_graphs(
        parents in prop::collection::vec(prop::option::of(0usize..8), 1..9),
        tab_memberships in prop::collection::vec(prop::collection::vec(0usize..6, 0..4), 1..9),
    ) {
        let count = parents.len().min(tab_memberships.len());
        let gids: Vec<GroupId> = (0..count).map(|i| GroupId::new(format!("g{i}"))).collect();
        let mut groups = Groups::new();
        for i in 0..count {
            let tabs: Vec<TabId> = tab_memberships[i]
                .iter()
                .map(|t| TabId::new(format!("t{t}")))
                .collect();
            let mut g = TabGroup::new(
                gids[i].clone(),
                WindowId::new("w1"),
                ProfileId::default_profile(),
                tabs,
                NOW,
            );
            g.parent_id = parents[i].map(|p| gids[p % count].clone());
            groups.insert(gids[i].clone(), Arc::new(g));
        }
        for t in 0..6 {
            let tid = format!("t{t}");
            let oracle = groups
                .values()
                .filter(|g| g.tab_ids.iter().any(|id| id.as_str() == tid))
                .max_by_key(|g| depth(&groups, g.id.as_str()))
                .map(|g| g.id.clone());
            prop_assert_eq!(innermost_group_of(&groups, &tid), oracle);
        }
    }

    #[test]
    fn history_queries_match_reference_oracle(
        raw in prop::collection::vec(
            (
                0usize..40,
                -500_000_000i64..500_000_000i64,
                0u32..50,
                prop::collection::vec(-500_000_000i64..500_000_000i64, 0..4),
                prop_oneof![Just("GitHub Docs"), Just("Rust Book"), Just("Café Guide"), Just("Ardia")],
            ),
            0..40,
        ),
        limit in 0usize..12,
        query in prop_oneof![Just(""), Just("git"), Just("RUST"), Just("café"), Just("zzz")],
    ) {
        let entries: Vec<HistoryEntry> = raw
            .into_iter()
            .enumerate()
            .map(|(i, (host, delta, visits, sample_deltas, title))| HistoryEntry {
                url: format!("https://s{host}.example.com/p/{i}"),
                title: format!("{title} {i}"),
                favicon: None,
                visits,
                last_visit: NOW.saturating_add(delta),
                visit_times: sample_deltas.into_iter().map(|d| NOW.saturating_add(d)).collect(),
            })
            .collect();
        let history = History::from_entries(entries);
        let all: Vec<&HistoryEntry> = history.entries().collect();

        let mut exp_recent = all.clone();
        exp_recent.sort_by_key(|e| std::cmp::Reverse(e.last_visit));
        exp_recent.truncate(limit);
        let got_recent = history.recent(limit);
        prop_assert_eq!(
            got_recent.iter().map(|e| e.url.as_str()).collect::<Vec<_>>(),
            exp_recent.iter().map(|e| e.url.as_str()).collect::<Vec<_>>(),
        );

        let mut exp_top = all.clone();
        exp_top.sort_by(|a, b| b.frecency(NOW).total_cmp(&a.frecency(NOW)));
        exp_top.truncate(limit);
        let got_top = history.top_sites(limit, NOW);
        prop_assert_eq!(
            got_top.iter().map(|e| e.url.as_str()).collect::<Vec<_>>(),
            exp_top.iter().map(|e| e.url.as_str()).collect::<Vec<_>>(),
        );

        let needle = query.trim().to_lowercase();
        let mut exp_search: Vec<&HistoryEntry> = if needle.is_empty() {
            all
        } else {
            all.into_iter()
                .filter(|e| {
                    e.url.to_lowercase().contains(&needle)
                        || e.title.to_lowercase().contains(&needle)
                })
                .collect()
        };
        exp_search.sort_by_key(|e| std::cmp::Reverse(e.last_visit));
        exp_search.truncate(limit);
        let got_search = history.search(query, limit);
        prop_assert_eq!(
            got_search.iter().map(|e| e.url.as_str()).collect::<Vec<_>>(),
            exp_search.iter().map(|e| e.url.as_str()).collect::<Vec<_>>(),
        );
    }

    #[test]
    fn omnibox_javascript_url_sanitization_is_complete_and_idempotent(
        nested_vs in 0usize..4,
        prefix_ws in prop::collection::vec(prop_oneof![Just(' '), Just('\t'), Just('\n'), Just('\r'), Just('\x01'), Just('\x7f')], 0..4),
        interleaved in prop::collection::vec(prop_oneof![Just('\t'), Just('\n'), Just('\r')], 0..3),
        payload in "[a-z0-9()]{0,12}",
    ) {
        let mut raw = String::new();
        for _ in 0..nested_vs {
            for c in &prefix_ws {
                raw.push(*c);
            }
            raw.push_str("ViEw-SoUrCe:");
        }
        for c in &prefix_ws {
            raw.push(*c);
        }
        let scheme = "JaVaScRiPt:";
        for (idx, ch) in scheme.chars().enumerate() {
            raw.push(ch);
            if idx < interleaved.len() {
                raw.push(interleaved[idx]);
            }
        }
        raw.push_str(&payload);
        prop_assert!(is_javascript_url(&raw), "missed javascript URL: {raw:?}");

        let mut js_only = String::new();
        for c in &prefix_ws {
            js_only.push(*c);
        }
        for (idx, ch) in scheme.chars().enumerate() {
            js_only.push(ch);
            if idx < interleaved.len() {
                js_only.push(interleaved[idx]);
            }
        }
        js_only.push_str(&payload);
        let stripped = without_javascript_scheme(&js_only);
        prop_assert_eq!(without_javascript_scheme(stripped), stripped);
        prop_assert!(!is_javascript_url(stripped));
    }

    #[test]
    fn split_view_normalized_produces_finite_positive_weights_summing_to_one(
        s0 in prop_oneof![any::<f64>(), Just(f64::NAN), Just(f64::INFINITY), Just(f64::NEG_INFINITY), Just(0.0), Just(-1.0), Just(1e308)],
        s1 in prop_oneof![any::<f64>(), Just(f64::NAN), Just(f64::INFINITY), Just(0.0), Just(1e308)],
        st0 in prop_oneof![any::<f64>(), Just(f64::NAN), Just(f64::INFINITY), Just(0.0), Just(1e308)],
        st1 in prop_oneof![any::<f64>(), Just(f64::NAN), Just(f64::INFINITY), Just(0.0), Just(1e308)],
    ) {
        let view = SplitView {
            id: SplitId::new("sp1"),
            window_id: WindowId::new("w1"),
            orientation: Orientation::Horizontal,
            slots: vec![
                SplitSlot::Pane { size: s0, tab_id: TabId::new("t1") },
                SplitSlot::Stack {
                    size: s1,
                    stack: [TabId::new("t2"), TabId::new("t3")],
                    stack_sizes: [st0, st1],
                },
            ],
            extra: Default::default(),
        };
        let norm = view.normalized();
        let total: f64 = norm.slots.iter().map(SplitSlot::size).sum();
        prop_assert!(total.is_finite());
        prop_assert!((total - 1.0).abs() < 1e-9, "slot sum {total} != 1.0");
        for slot in &norm.slots {
            prop_assert!(slot.size().is_finite() && slot.size() > 0.0);
            if let SplitSlot::Stack { stack_sizes, .. } = slot {
                let st_sum = stack_sizes[0] + stack_sizes[1];
                prop_assert!(stack_sizes[0].is_finite() && stack_sizes[0] > 0.0);
                prop_assert!(stack_sizes[1].is_finite() && stack_sizes[1] > 0.0);
                prop_assert!((st_sum - 1.0).abs() < 1e-9, "stack sum {st_sum} != 1.0");
            }
        }
        prop_assert!(norm.inserted(&TabId::new("t1"), &TabId::new("t2"), ardia_state::splits::SplitSide::Right).is_none());
    }

    #[test]
    fn sync_canonical_matches_reference_serializer(val in arb_json_value()) {
        prop_assert_eq!(canonical(&val), reference_canonical(&val));
    }

    #[test]
    fn sync_crdt_merge_satisfies_semilattice_laws(
        h_a in prop_oneof![Just("1700000000000-0001-dev1"), Just("1700000000000-0002-dev2")],
        h_b in prop_oneof![Just("1700000000000-0001-dev1"), Just("1700000000000-0002-dev2")],
        h_c in prop_oneof![Just("1700000000000-0001-dev1"), Just("1700000000000-0002-dev2")],
        seq_a in 1u64..4,
        seq_b in 1u64..4,
        seq_c in 1u64..4,
        v_a in arb_json_value(),
        v_b in arb_json_value(),
        v_c in arb_json_value(),
    ) {
        let mk_snap = |h: &str, dev: &str, seq: u64, v: &Value| SnapshotFile {
            v: 1,
            kind: "snapshot".into(),
            device: dev.into(),
            at: NOW,
            vv: BTreeMap::new(),
            seen: BTreeMap::new(),
            records: IndexMap::from([(
                "k".into(),
                SyncRecord {
                    h: h.into(),
                    o: (dev.into(), seq),
                    v: v.clone(),
                },
            )]),
        };
        let a = mk_snap(h_a, "d1", seq_a, &v_a);
        let b = mk_snap(h_b, "d2", seq_b, &v_b);
        let c = mk_snap(h_c, "d3", seq_c, &v_c);

        let run = |snaps: &[&SnapshotFile]| -> Option<SyncRecord> {
            let mut st = ScopeState::default();
            let mut clock = Clock::new("local", None);
            let mut changed = IndexSet::new();
            for s in snaps {
                ingest_snapshot(&mut st, s, &mut clock, &mut changed);
            }
            st.records.get("k").cloned()
        };

        prop_assert_eq!(run(&[&a, &b]), run(&[&b, &a]));
        prop_assert_eq!(run(&[&a, &b, &c]), run(&[&c, &a, &b]));
        prop_assert_eq!(run(&[&a, &a]), run(&[&a]));
    }

    #[test]
    fn sync_order_assign_positions_valid_and_strictly_increasing(
        raw in prop::collection::vec(
            prop::option::of(prop::string::string_regex("[0-9A-Za-z!@#_0]{0,6}").unwrap()),
            0..25,
        ),
    ) {
        let refs: Vec<Option<&str>> = raw.iter().map(|o| o.as_deref()).collect();
        let assigned = assign_positions(&refs);
        prop_assert_eq!(assigned.len(), raw.len());
        for p in &assigned {
            prop_assert!(!p.is_empty());
            prop_assert!(!p.ends_with('0'));
            prop_assert!(p.bytes().all(|b| b.is_ascii_alphanumeric()));
        }
        for pair in assigned.windows(2) {
            prop_assert!(pair[0] < pair[1], "not strictly increasing: {:?} >= {:?}", pair[0], pair[1]);
        }
    }

    #[test]
    fn tidy_untidied_order_matches_reference_with_splits_and_closes(
        sites in prop::collection::vec(0usize..4, 8..18),
        split_pair in prop::option::of(0usize..6),
        close_after in prop::collection::vec(0usize..18, 0..4),
    ) {
        let ids = IdGen::with_launch("prop");
        let mut state = BrowserState::from_session(SessionData::fresh(LoadOptions::default()), NOW);
        let win = state
            .apply(
                Action::OpenWindow {
                    kind: WindowKind::Main,
                    profile: None,
                    url: None,
                    frame: None,
                },
                NOW,
                &ids,
            )
            .unwrap()
            .window
            .unwrap();
        let mut tabs = Vec::new();
        for (i, site) in sites.iter().enumerate() {
            let t = state
                .apply(
                    Action::NewTab {
                        window: win.clone(),
                        tab: NewTab {
                            url: Some(format!("https://site{site}.example.com/p/{i}")),
                            background: true,
                            ..NewTab::default()
                        },
                    },
                    NOW + i as Millis,
                    &ids,
                )
                .unwrap()
                .tab
                .unwrap();
            tabs.push(t);
        }
        if let Some(sp) = split_pair {
            let a = sp % tabs.len();
            let b = (a + 1) % tabs.len();
            if a != b {
                let _ = state.apply(
                    Action::SplitTabs {
                        tabs: vec![tabs[a].clone(), tabs[b].clone()],
                        orientation: Orientation::Horizontal,
                    },
                    NOW + 100,
                    &ids,
                );
            }
        }
        let offered_before = offers_tidy_tabs(&state, win.as_str(), None);
        let plan = tidy_plan_in(&state, win.as_str(), None, TidyScope::Tabs);
        prop_assert_eq!(offered_before, plan.is_some());
        if let Some(plan) = plan
            && let Some(tidied) = tidied_by(&state, win.as_str(), &plan)
        {
            let _ = state.apply(
                Action::TidyTabs {
                    window: win.clone(),
                    profile: None,
                },
                NOW + 200,
                &ids,
            );
            let offered_after = offers_tidy_tabs(&state, win.as_str(), None);
            let plan_after = tidy_plan_in(&state, win.as_str(), None, TidyScope::Tabs);
            prop_assert_eq!(offered_after, plan_after.is_some() && state.window(win.as_str()).unwrap().tab_ids.len() > 6);
            for idx in close_after {
                let t = tabs[idx % tabs.len()].clone();
                let _ = state.apply(
                    Action::CloseTabs {
                        tabs: vec![t],
                        last_closes_window: false,
                    },
                    NOW + 300,
                    &ids,
                );
            }
            prop_assert_eq!(
                untidied_order(&state, &tidied),
                reference_untidied_order(&state, &tidied)
            );
        }
    }
}

#[test]
fn session_hydration_repairs_duplicate_splits_bad_groups_and_section_order() {
    let raw = json!({
        "version": 1,
        "profiles": {
            "default": { "id": "default", "name": "Personal" },
            "work": { "id": "work", "name": "Work" }
        },
        "profileOrder": ["default", "work", "default"],
        "windows": {
            "w1": {
                "id": "w1",
                "kind": "main",
                "profileId": "default",
                "tabIds": ["t_reg", "t_tile", "t_pin", "t_work", "t_reg"],
                "activeTabIds": { "default": "t_reg", "work": "t_work" }
            }
        },
        "windowOrder": ["w1", "w1", "missing"],
        "tabs": {
            "t_reg": { "id": "t_reg", "windowId": "w1", "profileId": "default", "url": "https://a.example", "title": "A" },
            "t_tile": { "id": "t_tile", "windowId": "w1", "profileId": "default", "url": "https://b.example", "title": "B", "pin": { "as": "tile" }, "pinnedUrl": "https://b.example" },
            "t_pin": { "id": "t_pin", "windowId": "w1", "profileId": "default", "url": "https://c.example", "title": "C", "pin": { "as": "row" }, "pinnedUrl": "https://c.example" },
            "t_work": { "id": "t_work", "windowId": "w1", "profileId": "work", "url": "https://d.example", "title": "D" }
        },
        "groups": {
            "g1": {
                "id": "g1",
                "windowId": "w1",
                "profileId": "default",
                "name": "Mixed",
                "tabIds": ["t_reg", "t_tile", "t_work", "t_reg"]
            }
        },
        "splits": {
            "s1": {
                "id": "s1",
                "windowId": "w1",
                "orientation": "horizontal",
                "slots": [
                    { "size": 0.5, "tabId": "t_reg" },
                    { "size": 0.5, "tabId": "t_reg" }
                ]
            },
            "s2": {
                "id": "s2",
                "windowId": "w1",
                "orientation": "horizontal",
                "slots": [
                    { "size": 0.5, "tabId": "t_reg" },
                    { "size": 0.5, "tabId": "t_pin" }
                ]
            }
        }
    });
    let doc = match raw {
        Value::Object(m) => m,
        _ => unreachable!(),
    };
    let (data, _) = session_from_doc(doc, LoadOptions::default());
    let state = BrowserState::from_session(data, NOW);
    check_invariants(&state);
    let w = state.window("w1").unwrap();
    let tile_pos = w
        .tab_ids
        .iter()
        .position(|t| t.as_str() == "t_tile")
        .unwrap();
    let pin_pos = w
        .tab_ids
        .iter()
        .position(|t| t.as_str() == "t_pin")
        .unwrap();
    let reg_pos = w
        .tab_ids
        .iter()
        .position(|t| t.as_str() == "t_reg")
        .unwrap();
    assert!(tile_pos < pin_pos);
    assert!(pin_pos < reg_pos);
    if let Some(g) = state.group("g1") {
        assert!(!g.tab_ids.iter().any(|t| t.as_str() == "t_tile"));
        assert!(!g.tab_ids.iter().any(|t| t.as_str() == "t_work"));
    }
    let mut split_tabs = HashSet::new();
    for split in state.splits.values() {
        for t in split.tab_ids() {
            assert!(split_tabs.insert(t));
        }
    }
}

#[test]
fn sync_snapshot_held_below_and_journal_guards_and_raise_applied_overflow() {
    let mut state = ScopeState::default();
    let mut clock = Clock::new("dev-a", None);
    let mut changed = IndexSet::new();

    state.put_record(
        "local_kept",
        SyncRecord {
            h: "1700000000100-0001-dev-b".into(),
            o: ("dev-b".into(), 5),
            v: json!({"v": 1}),
        },
    );
    let snap = SnapshotFile {
        v: 1,
        kind: "snapshot".into(),
        device: "dev-c".into(),
        at: NOW,
        vv: BTreeMap::from([("dev-b".into(), 10)]),
        seen: BTreeMap::new(),
        records: IndexMap::from([(
            "bad_rec".into(),
            SyncRecord {
                h: "not-a-valid-hlc".into(),
                o: ("dev-b".into(), 3),
                v: json!({"bad": true}),
            },
        )]),
    };
    ingest_snapshot(&mut state, &snap, &mut clock, &mut changed);
    assert!(state.records.contains_key("local_kept"));
    assert_eq!(state.vv.get("dev-b").copied(), Some(2));

    let mut jstate = ScopeState::default();
    jstate.put_record(
        "k",
        SyncRecord {
            h: "1700000000500-0001-dev-z".into(),
            o: ("dev-z".into(), 1),
            v: json!({"fresh": true}),
        },
    );
    jstate.put_base("k", canonical(&json!({"fresh": true})));
    let batches = vec![LogFile {
        v: 1,
        kind: "log".into(),
        device: "dev-a".into(),
        seq: 1,
        at: NOW,
        ops: vec![
            SyncOp {
                k: "k".into(),
                h: "1700000000001-0001-dev-a".into(),
                v: Value::Null,
            },
            SyncOp {
                k: "corrupt".into(),
                h: "invalid-hlc".into(),
                v: json!({"x": 1}),
            },
        ],
    }];
    restore_journal(&mut jstate, &batches, &mut clock, 0);
    assert!(jstate.base.contains_key("k"));
    assert!(!jstate.records.contains_key("corrupt"));

    let mut o_state = ScopeState::default();
    o_state
        .extra
        .insert("dev-b".into(), vec![u64::MAX, u64::MAX, u64::MAX - 1]);
    raise_applied(&mut o_state, "dev-b", u64::MAX - 2);
    assert_eq!(o_state.vv.get("dev-b").copied(), Some(u64::MAX));
    assert!(!o_state.extra.contains_key("dev-b"));
}

#[test]
fn close_tabs_batch_records_exact_profile_indices_and_valid_successor() {
    let ids = IdGen::with_launch("close");
    let mut state = BrowserState::from_session(SessionData::fresh(LoadOptions::default()), NOW);
    let _ = state.apply(
        Action::UpdateSettings {
            patch: SettingsPatch(vec![("afterClosingTab".into(), json!("tabBelow"))]),
            from_sync: false,
        },
        NOW,
        &ids,
    );
    let win = state
        .apply(
            Action::OpenWindow {
                kind: WindowKind::Main,
                profile: None,
                url: None,
                frame: None,
            },
            NOW,
            &ids,
        )
        .unwrap()
        .window
        .unwrap();
    let mut tabs = Vec::new();
    for i in 0..8 {
        let t = state
            .apply(
                Action::NewTab {
                    window: win.clone(),
                    tab: NewTab {
                        url: Some(format!("https://tab{i}.example.com/")),
                        background: true,
                        ..NewTab::default()
                    },
                },
                NOW + i,
                &ids,
            )
            .unwrap()
            .tab
            .unwrap();
        tabs.push(t);
    }
    let expected_indices: HashMap<TabId, Option<usize>> = tabs
        .iter()
        .map(|t| {
            let tab = state.tab(t.as_str()).unwrap();
            (
                t.clone(),
                state.profile_index(&tab.window_id, &tab.profile_id, &tab.id),
            )
        })
        .collect();
    let to_close = vec![tabs[1].clone(), tabs[4].clone(), tabs[6].clone()];
    state
        .apply(
            Action::CloseTabs {
                tabs: to_close,
                last_closes_window: false,
            },
            NOW + 50,
            &ids,
        )
        .unwrap();
    check_invariants(&state);
    for closed in &state.closed.tabs {
        if let Some(tid) = &closed.tab_id
            && let Some(expected) = expected_indices.get(tid)
        {
            assert_eq!(closed.profile_index, *expected);
        }
    }
}

#[test]
fn offers_tidy_tabs_cache_invalidates_when_new_tab_opens_changes() {
    let ids = IdGen::with_launch("tidy-setting");
    let mut state = BrowserState::from_session(SessionData::fresh(LoadOptions::default()), NOW);
    let _ = state.apply(
        Action::UpdateSettings {
            patch: SettingsPatch(vec![("newTabOpens".into(), json!("page"))]),
            from_sync: false,
        },
        NOW,
        &ids,
    );
    let win = state
        .apply(
            Action::OpenWindow {
                kind: WindowKind::Main,
                profile: None,
                url: None,
                frame: None,
            },
            NOW,
            &ids,
        )
        .unwrap()
        .window
        .unwrap();
    for i in 0..6 {
        let host = if i < 2 { "dup" } else { "uniq" };
        state
            .apply(
                Action::NewTab {
                    window: win.clone(),
                    tab: NewTab {
                        url: Some(format!(
                            "https://{host}{}.example.com/{i}",
                            if i < 2 { 0 } else { i }
                        )),
                        background: true,
                        ..NewTab::default()
                    },
                },
                NOW + i,
                &ids,
            )
            .unwrap();
    }
    assert!(offers_tidy_tabs(&state, win.as_str(), None));
    state
        .apply(
            Action::UpdateSettings {
                patch: SettingsPatch(vec![("newTabOpens".into(), json!("commandBar"))]),
                from_sync: false,
            },
            NOW + 10,
            &ids,
        )
        .unwrap();
    assert!(!offers_tidy_tabs(&state, win.as_str(), None));
    state
        .apply(
            Action::UpdateSettings {
                patch: SettingsPatch(vec![("newTabOpens".into(), json!("page"))]),
                from_sync: false,
            },
            NOW + 20,
            &ids,
        )
        .unwrap();
    assert!(offers_tidy_tabs(&state, win.as_str(), None));
}

#[test]
fn history_search_matches_non_ascii_folding_to_ascii_needle() {
    let history = History::from_entries(vec![HistoryEntry {
        url: "https://example.com/temp".into(),
        title: "\u{212A}elvin \u{0130}stanbul".into(),
        favicon: None,
        visits: 1,
        last_visit: NOW,
        visit_times: vec![NOW],
    }]);
    assert_eq!(history.search("kelvin", 5).len(), 1);
    assert_eq!(history.search("i", 5).len(), 1);
}

#[test]
fn split_view_normalized_rejects_zero_and_negative_weights_summing_to_one() {
    for (s0, s1, st0, st1) in [(0.0, 1.0, 0.0, 1.0), (-1.0, 2.0, -0.5, 1.5)] {
        let view = SplitView {
            id: SplitId::new("sp_bad_sum1"),
            window_id: WindowId::new("w1"),
            orientation: Orientation::Horizontal,
            slots: vec![
                SplitSlot::Pane {
                    size: s0,
                    tab_id: TabId::new("t1"),
                },
                SplitSlot::Stack {
                    size: s1,
                    stack: [TabId::new("t2"), TabId::new("t3")],
                    stack_sizes: [st0, st1],
                },
            ],
            extra: Default::default(),
        };
        let norm = view.normalized();
        let total: f64 = norm.slots.iter().map(SplitSlot::size).sum();
        assert!((total - 1.0).abs() < 1e-9);
        for slot in &norm.slots {
            assert!(slot.size().is_finite() && slot.size() > 0.0);
            if let SplitSlot::Stack { stack_sizes, .. } = slot {
                assert!(stack_sizes[0] > 0.0 && stack_sizes[1] > 0.0);
                assert!(((stack_sizes[0] + stack_sizes[1]) - 1.0).abs() < 1e-9);
            }
        }
    }
}
