use ardia_state::{BrowserState, ProfileId};
use ardia_theme::ProfileColor;
use gpui::{
    AnyElement, Hsla, IntoElement, ParentElement, SharedString, Styled, div, prelude::*, rgba,
};

use crate::primitives::theme_bridge::hsla;
use crate::profiles::{DataGroup, profile_names, tokens};
use crate::scale::px;

pub const STACK_DOT: f32 = 12.0;
pub const TITLE: &str = "Create a Profile";
pub const SUBTITLE: &str =
    "Profiles separate your logins, cookies, passwords, extensions, history and bookmarks.";

#[derive(Clone, Debug, PartialEq)]
pub struct CreateForm {
    pub color: ProfileColor,
    pub share: bool,
    pub share_with: Option<ProfileId>,
}

pub fn share_title(single: bool) -> &'static str {
    if single {
        "Share data with current profile"
    } else {
        "Share data with another profile"
    }
}

pub fn share_description(single: bool) -> &'static str {
    if single {
        "This profile will share your cookies, logins, passwords, extensions, bookmarks and history with your current profile. Tabs stay separate."
    } else {
        "This profile will share your cookies, logins, passwords, extensions, bookmarks and history with another profile you choose. Tabs stay separate."
    }
}

pub fn name_prompt(state: &BrowserState) -> &'static str {
    if state.settings.spaces_enabled {
        "Space name"
    } else {
        "Profile name"
    }
}

pub fn chosen_name(typed: &str, state: &BrowserState) -> String {
    let name = typed.trim();
    if name.is_empty() {
        let kind = if state.settings.spaces_enabled {
            "Space"
        } else {
            "Profile"
        };
        format!("{kind} {}", state.profile_order.len() + 1)
    } else {
        name.to_owned()
    }
}

pub fn selected_group<'a>(
    groups: &'a [DataGroup],
    share_with: Option<&ProfileId>,
) -> Option<&'a DataGroup> {
    share_with
        .and_then(|id| groups.iter().find(|g| g.profile_ids.contains(id)))
        .or_else(|| groups.first())
}

pub fn color_stack(colors: &[Hsla], dark: bool, diameter: f32) -> AnyElement {
    let shown = &colors[..colors.len().min(4)];
    let ring: Hsla = rgba(if dark {
        tokens::STACK_RING_DARK
    } else {
        tokens::STACK_RING_LIGHT
    })
    .into();
    div()
        .flex_none()
        .flex()
        .w(px(
            diameter + shown.len().saturating_sub(1) as f32 * diameter * 0.6
        ))
        .children(shown.iter().enumerate().map(|(i, color)| {
            div()
                .flex_none()
                .size(px(diameter))
                .rounded_full()
                .bg(*color)
                .border(px(1.))
                .border_color(ring)
                .when(i > 0, |this| this.ml(px(-diameter * 0.4)))
        }))
        .into_any_element()
}

pub fn group_swatches(state: &BrowserState, group: &DataGroup) -> Vec<Hsla> {
    group
        .profile_ids
        .iter()
        .map(|id| {
            state.profile(id.as_str()).map_or_else(
                || rgba(tokens::UNKNOWN_SWATCH).into(),
                |profile| hsla(profile.color.preset().spec().swatch),
            )
        })
        .collect()
}

pub fn group_label(state: &BrowserState, group: &DataGroup) -> SharedString {
    if state.settings.spaces_enabled {
        return ardia_state::profile_circles::local_name(state, &group.data_id).into();
    }
    let names: Vec<String> = group
        .profile_ids
        .iter()
        .filter_map(|id| state.profile(id.as_str()).map(|p| p.name.clone()))
        .collect();
    SharedString::from(profile_names(&names))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_fall_back_like_the_store() {
        let mut state = BrowserState::default();
        state.profile_order = std::sync::Arc::new(vec![ProfileId::default_profile()]);
        assert_eq!(chosen_name("  Work ", &state), "Work");
        assert_eq!(chosen_name("   ", &state), "Profile 2");
        std::sync::Arc::make_mut(&mut state.settings).spaces_enabled = true;
        assert_eq!(chosen_name("   ", &state), "Space 2");
        assert_eq!(chosen_name("  Study ", &state), "Study");
    }

    #[test]
    fn share_copy_depends_on_group_count() {
        assert_eq!(share_title(true), "Share data with current profile");
        assert!(share_description(false).contains("another profile you choose"));
    }

    #[test]
    fn selected_group_defaults_to_the_first() {
        let groups = vec![
            DataGroup {
                data_id: "a".into(),
                profile_ids: vec![ProfileId::new("a")],
            },
            DataGroup {
                data_id: "b".into(),
                profile_ids: vec![ProfileId::new("b"), ProfileId::new("c")],
            },
        ];
        assert_eq!(
            selected_group(&groups, Some(&ProfileId::new("c"))).map(|g| g.data_id.as_str()),
            Some("b")
        );
        assert_eq!(
            selected_group(&groups, None).map(|g| g.data_id.as_str()),
            Some("a")
        );
    }
}
