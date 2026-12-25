use super::*;
use ardia_state::actions::{GroupPatch, PageUpdate};
use ardia_state::groups::GroupColor;

const NAME: &str = "minimal-groups";
const SIZE: (u32, u32) = (420, 460);

fn titled(host: &MockUiHost, window: &WindowId, title: &str) -> TabId {
    let slug = title.to_lowercase().replace(' ', "-");
    let tab = host
        .store()
        .dispatch(Action::NewTab {
            window: window.clone(),
            tab: NewTab {
                url: Some(format!("https://{slug}.example/")),
                ..NewTab::default()
            },
        })
        .expect("a new tab")
        .tab
        .expect("the tab");
    host.dispatch(Action::UpdatePage {
        tab: tab.clone(),
        update: PageUpdate {
            title: Some(title.to_owned()),
            ..PageUpdate::default()
        },
    });
    tab
}

fn open(appearance: &str) -> (Shot, TabId) {
    let mut first = None;
    let mut shot = Shot::open(|host, window| {
        host.dispatch(Action::UpdateSettings {
            patch: SettingsPatch::new()
                .set("minimalismMode", true)
                .set("appearance", appearance),
            from_sync: false,
        });
        for (name, color, titles) in [
            (
                "Reading",
                GroupColor::Orange,
                ["Essays", "Papers"].as_slice(),
            ),
            (
                "Goa trip",
                GroupColor::Green,
                &["Beach stays", "Palolem map"],
            ),
            (
                "Work",
                GroupColor::Blue,
                &[
                    "Sidebar redesign",
                    "Pull requests",
                    "Launch notes",
                    "Launch plan",
                ],
            ),
        ] {
            let tabs: Vec<TabId> = titles.iter().map(|t| titled(host, window, t)).collect();
            host.dispatch(Action::CreateGroup {
                tabs: tabs.clone(),
                name: name.into(),
            });
            if name == "Work" {
                host.dispatch(Action::CreateGroup {
                    tabs: tabs[2..].to_vec(),
                    name: "Launch".into(),
                });
                first = tabs.first().cloned();
            }
            let groups = host.store().snapshot();
            for group in groups.groups.values() {
                let color = match group.name.as_str() {
                    "Launch" => GroupColor::Purple,
                    named if named == name => color,
                    _ => continue,
                };
                host.dispatch(Action::UpdateGroup {
                    group: group.id.clone(),
                    patch: GroupPatch {
                        color: Some(Some(color)),
                        ..GroupPatch::default()
                    },
                });
            }
        }
    });
    let first = first.expect("the first Work tab");
    shot.act(Action::ActivateTab { tab: first.clone() });
    let state = shot.host.store().snapshot();
    for reading in state.groups.values().filter(|g| g.name == "Reading") {
        shot.act(Action::UpdateGroup {
            group: reading.id.clone(),
            patch: GroupPatch {
                collapsed: Some(true),
                ..GroupPatch::default()
            },
        });
    }
    (shot, first)
}

pub(super) fn film_groups_in_minimalism() {
    let look = ardia_theme::theme_look::active_look();
    golden::pin_the_fonts();
    for appearance in ["light", "dark"] {
        let (mut shot, first) = open(appearance);
        shot.save(&format!("{NAME}-{appearance}"), 0, SIZE.1);
        let row = bounds_of(&mut shot, &format!("tab-row:{}", first.as_str()));
        let header = Point::new(row.center().x, row.top() - row.size.height / 2.);
        let film = format!("{NAME}-film-{appearance}");
        let mut n = 0;
        let mut hold = |shot: &mut Shot, frames: usize| {
            for _ in 0..frames {
                shot.film_frame(&film, n, SIZE.0, SIZE.1);
                ardia_ui::sidebar::motion_clock::advance(FRAME);
                n += 1;
            }
        };
        hold(&mut shot, 20);
        for _ in 0..2 {
            shot.pointer(header);
            hold(&mut shot, 10);
            click(&mut shot, header, 1);
            hold(&mut shot, 35);
        }
    }
    ardia_theme::theme_look::set_active_look(look);
}
