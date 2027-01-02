use super::*;

fn mirrored_group() -> (BrowserState, [WindowId; 2]) {
    let mut s = state();
    let (first, profile) = open_window(&mut s, WindowKind::Main);
    let tabs = vec![s.windows[&first].tab_ids[0].clone()];
    let group = act(
        &mut s,
        Action::GroupTabs {
            tabs,
            name: "Reading".into(),
            pinned: true,
        },
    )
    .group
    .unwrap();
    let key = s.groups[&group].pin_key().to_owned();
    let (second, _) = open_window(&mut s, WindowKind::Main);
    assert_eq!(s.groups.values().filter(|g| g.pin_key() == key).count(), 2);
    act(
        &mut s,
        Action::CreateProfileAs {
            id: ProfileId::new("work"),
            name: "Work".into(),
            color: None,
            icon: None,
        },
    );
    let config = AirTrafficConfig::from_value(&json!({
        "rules": [
            {"id":"reading","enabled":true,"from":null,"when":{"kind":"any"},
             "open":"tab","profileId":profile,"groupKey":key},
            {"id":"little","enabled":true,"from":null,"when":{"kind":"any"},
             "open":"littleArdia","profileId":"work"}
        ]
    }));
    act(&mut s, Action::SetAirTraffic { config });
    (s, [first, second])
}

#[test]
fn external_links_follow_the_last_focused_copy_of_a_pinned_group() {
    let (mut s, windows) = mirrored_group();
    let mut other = s.clone();
    let fallback = AirTrafficConfig {
        fallback: Some(s.air_traffic.rules[0].target.clone()),
        fallback_chosen: true,
        ..Default::default()
    };
    act(&mut other, Action::SetAirTraffic { config: fallback });
    for window in &windows {
        focus(&mut s, window);
        focus(&mut other, window);
        let group = s.groups.values().find(|g| &g.window_id == window).unwrap();
        let expected = LinkPlan::NewTab {
            window: window.clone(),
            profile: group.profile_id.clone(),
            group: Some(group.id.clone()),
        };
        for routed in [&s, &other] {
            let plan = plan_link(
                routed,
                "https://example.org/",
                &LinkSource::default(),
                Batch::SINGLE,
            );
            assert_eq!(plan, expected);
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Change {
    DisableReading,
    PreferLittle,
    DeleteWork,
    Ungroup,
    LeaveWindow,
}

fn change(s: &mut BrowserState, event: Change, windows: &[WindowId; 2], minimize: bool) {
    use crate::link_activation::{KeyCandidate, pick_key};
    match event {
        Change::DisableReading | Change::PreferLittle => {
            let mut config = (*s.air_traffic).clone();
            if event == Change::PreferLittle {
                assert!(config.place("little", 0));
            } else {
                config
                    .rules
                    .iter_mut()
                    .find(|r| r.id == "reading")
                    .unwrap()
                    .enabled = false;
            }
            act(s, Action::SetAirTraffic { config });
        }
        Change::DeleteWork => {
            let profile = ProfileId::new("work");
            act(s, Action::DeleteProfile { profile });
        }
        Change::Ungroup => {
            let group = s.groups.values().next().unwrap().id.clone();
            act(s, Action::Ungroup { group });
            assert!(s.groups.is_empty());
        }
        Change::LeaveWindow => {
            let visible = KeyCandidate {
                visible: true,
                miniaturized: false,
                can_become_key: true,
                normal_level: true,
                browser: true,
                on_active_space: true,
            };
            let leaving = KeyCandidate {
                visible: minimize,
                miniaturized: minimize,
                ..visible
            };
            let next = pick_key(false, &[leaving, visible]).unwrap();
            assert_eq!(next, 1);
            focus(s, &windows[next]);
        }
    }
}

fn check_arrival(
    s: &BrowserState,
    remaining: &[Change],
    windows: &[WindowId; 2],
    index: usize,
) -> LinkPlan {
    use state::air_traffic::RoutedBy;
    use state::ids::RuleId;
    let batch = Batch {
        index,
        len: 2,
        id: 1,
    };
    let url = ["https://example.org/a", "https://example.org/b"][index];
    let source = LinkSource::default();
    let reading = remaining.contains(&Change::DisableReading);
    let work = remaining.contains(&Change::DeleteWork);
    let reading_first = remaining.contains(&Change::PreferLittle);
    let little = work && (!reading || !reading_first);
    let by = if little {
        Some(RoutedBy::Rule(RuleId::new("little")))
    } else if reading {
        Some(RoutedBy::Rule(RuleId::new("reading")))
    } else {
        None
    };
    assert_eq!(s.route_link(url, &source).by, by, "{remaining:?}");
    let plan = plan_link(s, url, &source, batch);
    let expected = if little {
        LinkPlan::NewWindow {
            kind: WindowKind::LittleArdia,
            profile: ProfileId::new("work"),
        }
    } else {
        let window = &windows[usize::from(!remaining.contains(&Change::LeaveWindow))];
        let group = (reading && remaining.contains(&Change::Ungroup)).then(|| {
            let copy = s.groups.values().find(|g| &g.window_id == window).unwrap();
            copy.id.clone()
        });
        LinkPlan::NewTab {
            window: window.clone(),
            profile: ProfileId::default_profile(),
            group,
        }
    };
    assert_eq!(plan, expected, "{remaining:?}");
    plan
}

fn explore(
    s: &BrowserState,
    remaining: &[Change],
    windows: &[WindowId; 2],
    minimize: bool,
    held: &mut Vec<LinkPlan>,
) -> usize {
    held.push(check_arrival(s, remaining, windows, 1));
    let first = check_arrival(s, remaining, windows, 0);
    for pending in held.iter().chain([&first]) {
        let live = revalidated(s, pending.clone()).expect("a regular link must still open");
        assert!(s.profiles.contains_key(live.profile()));
        if let LinkPlan::NewTab {
            window,
            profile,
            group,
        } = live
        {
            assert_eq!(s.windows[&window].kind, WindowKind::Main);
            if let Some(id) = group {
                assert_eq!(s.groups[&id].window_id, window);
                assert_eq!(s.groups[&id].profile_id, profile);
            }
        }
    }
    let mut pairs = held.len();
    for i in 0..remaining.len() {
        let mut next = s.clone();
        let mut rest = remaining.to_vec();
        change(&mut next, rest.remove(i), windows, minimize);
        pairs += explore(&next, &rest, windows, minimize, held);
    }
    held.pop();
    pairs
}

#[test]
fn link_pairs_across_every_order_of_edits_deletions_and_focus_loss() {
    use Change::*;
    let (mut s, windows) = mirrored_group();
    focus(&mut s, &windows[0]);
    let changes = [
        DisableReading,
        PreferLittle,
        DeleteWork,
        Ungroup,
        LeaveWindow,
    ];
    for minimize in [true, false] {
        assert_eq!(
            explore(&s, &changes, &windows, minimize, &mut Vec::new()),
            1631
        );
    }
}
