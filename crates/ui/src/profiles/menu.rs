use state::windows::{BrowserWindow, WindowKind};
use state::{Action, BrowserState, NewTab, ProfileId, ProfilePatch, TabId};
use theme::ProfileColor;

use crate::icon_picker::Anchor;
use crate::msg::Msg;
use crate::popovers::context_menu::{MenuEntry, MenuItem, sections};
use crate::popovers::menu_items::{has_awake_page, visible_with_active};
use crate::primitives::icons::Icon;
use crate::primitives::theme_bridge::hsla;
use crate::profiles::layer::{PeopleMsg, ProfilePlace};

pub fn icon_title(has_icon: bool) -> &'static str {
    if has_icon {
        "Change Icon…"
    } else {
        "Add Icon…"
    }
}

fn leave_profile(
    state: &BrowserState,
    window: &BrowserWindow,
    profile: &ProfileId,
) -> Option<Action> {
    let next = state
        .profile_order
        .iter()
        .find(|id| *id != profile && state.profiles.contains_key(*id));
    if let Some(next) = next.filter(|_| window.kind != WindowKind::Incognito) {
        return Some(Action::SwitchProfile {
            window: window.id.clone(),
            profile: next.clone(),
        });
    }
    let on_empty_tab = state
        .active_tab(window.id.as_str())
        .is_some_and(|tab| tab.url.is_empty());
    (!on_empty_tab).then(|| Action::NewTab {
        window: window.id.clone(),
        tab: NewTab::default(),
    })
}

pub fn sleep_all_item(
    state: &BrowserState,
    window: &BrowserWindow,
    profile: &ProfileId,
) -> MenuEntry {
    let leaving = window.profile_id == *profile;
    let sleepers: Vec<TabId> = state
        .tabs
        .values()
        .filter(|tab| tab.profile_id == *profile && has_awake_page(state, tab))
        .filter(|tab| {
            !state.windows.values().any(|shown_in| {
                !(leaving && shown_in.id == window.id) && visible_with_active(state, shown_in, tab)
            })
        })
        .map(|tab| tab.id.clone())
        .collect();
    let mut item = MenuItem::new("profile-sleep", "Sleep All Tabs")
        .icon(Icon::Moon)
        .enabled(!sleepers.is_empty())
        .msg(Msg::Count("tabs_slept_from_menu"));
    if leaving && let Some(action) = leave_profile(state, window, profile) {
        item = item.msg(Msg::Store(action));
    }
    item.msg(Msg::SleepFromMenu(sleepers)).entry()
}

pub fn profile_item_menu(
    state: &BrowserState,
    window: &BrowserWindow,
    profile: &ProfileId,
    anchor: Option<Anchor>,
) -> Vec<MenuEntry> {
    let Some(found) = state.profile(profile.as_str()) else {
        return Vec::new();
    };
    let current = found.color.preset();
    let colors = ProfileColor::ALL
        .into_iter()
        .map(|color| {
            MenuItem::new(format!("profile-color:{}", color.key()), color.spec().name)
                .swatch(Some(hsla(color.spec().swatch)))
                .checked(color == current)
                .msg(Msg::Store(Action::UpdateProfile {
                    profile: profile.clone(),
                    patch: ProfilePatch {
                        color: Some(color),
                        ..ProfilePatch::default()
                    },
                }))
                .entry()
        })
        .collect();
    sections(vec![
        vec![
            MenuItem::new("profile-rename", "Rename…")
                .icon(Icon::Pencil)
                .msg(Msg::People(PeopleMsg::Rename(profile.clone())))
                .entry(),
            MenuItem::new("profile-icon", icon_title(found.icon.is_some()))
                .icon(Icon::Photo)
                .msg(Msg::People(PeopleMsg::AnchorAt(anchor)))
                .msg(Msg::People(PeopleMsg::OpenIconPicker {
                    profile: profile.clone(),
                    place: ProfilePlace::Sidebar,
                }))
                .entry(),
            MenuEntry::submenu("profile-color", "Color", Some(Icon::Palette), colors),
        ],
        vec![
            sleep_all_item(state, window, profile),
            MenuItem::new("profile-settings", "Profile Settings…")
                .icon(Icon::Gear)
                .msg(Msg::ProfileSettings(profile.clone()))
                .entry(),
        ],
    ])
}

pub fn anchor_at(at: Option<gpui::Point<gpui::Pixels>>) -> Option<Anchor> {
    at.map(|at| Anchor {
        x: crate::scale::points(at.x),
        y: crate::scale::points(at.y),
        width: 0.0,
        height: 0.0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::popovers::context_menu::{find, titles};
    use state::WindowId;
    use state::profiles::Profile;
    use std::sync::Arc;

    #[test]
    fn sidebar_item_menu_matches_the_old_order() {
        let mut state = BrowserState::default();
        let id = ProfileId::new("work");
        let mut profile = Profile::new(id.clone(), "Work", ProfileColor::Blue, Default::default());
        Arc::make_mut(&mut state.profiles).insert(id.clone(), Arc::new(profile.clone()));
        let window = BrowserWindow::new(WindowId::new("w1"), WindowKind::Main, id.clone(), 0);
        let menu = profile_item_menu(&state, &window, &id, None);
        assert_eq!(
            titles(&menu),
            vec![
                "Rename…",
                "Add Icon…",
                "Color",
                "-",
                "Sleep All Tabs",
                "Profile Settings…"
            ]
        );
        let Some(MenuEntry::Submenu(colors)) = find(&menu, &["Color"]) else {
            panic!("no color submenu");
        };
        assert_eq!(colors.children.len(), 9);
        assert!(matches!(
            find(&menu, &["Color", "Blue"]),
            Some(MenuEntry::Item(item)) if item.checked
        ));
        profile.icon = Some("🏠".into());
        profile.theme = Some(Arc::new(theme::ProfileTheme::starting(
            ProfileColor::Blue.spec().swatch,
        )));
        Arc::make_mut(&mut state.profiles).insert(id.clone(), Arc::new(profile));
        assert!(
            matches!(
                find(&profile_item_menu(&state, &window, &id, None), &["Color", "Blue"]),
                Some(MenuEntry::Item(item)) if item.checked
            ),
            "a profile with its own look still checks its colour, as the old menu did"
        );
        assert_eq!(
            titles(&profile_item_menu(&state, &window, &id, None))[1],
            "Change Icon…"
        );
        assert!(profile_item_menu(&state, &window, &ProfileId::new("gone"), None).is_empty());
    }
}
