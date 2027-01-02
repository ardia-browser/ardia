use std::sync::Arc;

use gpui::{AnyElement, InteractiveElement, IntoElement, ParentElement, SharedString, div};
use state::GroupId;
use state::groups::{GroupColor, TabGroup};
use state::settings::GroupIcon;
use theme::layout::sidebar;

use super::{folder_art, group_tint, has_own_icon};
use crate::primitives::favicon::{Favicon, favicon_of, render_favicon, tab_favicon_of};
use crate::sidebar::tab_row::row_id;
use crate::window::chrome::Chrome;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Lead {
    OwnIcon,
    SiteIcon,
    Folder,
}

pub(crate) fn lead_of(own_icon: Option<&str>, setting: GroupIcon, has_tab: bool) -> Lead {
    if own_icon.is_some_and(|icon| has_own_icon(Some(icon))) {
        Lead::OwnIcon
    } else if setting == GroupIcon::Site && has_tab {
        Lead::SiteIcon
    } else {
        Lead::Folder
    }
}

pub(crate) fn own_icon(c: &Chrome, icon: Option<&str>) -> Option<Favicon> {
    let icon = icon.filter(|icon| has_own_icon(Some(icon)))?;
    Some(c.resolve_favicon(favicon_of("", None, Some(icon), ""), &c.window.profile_id))
}

fn group_site_icon(c: &Chrome, group: &TabGroup) -> Option<Favicon> {
    let has_tab = group.tab_ids.iter().any(|id| c.state.tabs.contains_key(id));
    if lead_of(group.icon.as_deref(), c.state.settings.group_icon, has_tab) != Lead::SiteIcon {
        return None;
    }
    let tab = group.tab_ids.iter().find_map(|id| c.state.tabs.get(id))?;
    Some(c.resolve_page_favicon(tab_favicon_of(tab), &tab.url, &tab.profile_id))
}

pub(crate) fn group_lead(c: &Chrome, group: &TabGroup) -> Option<Favicon> {
    own_icon(c, group.icon.as_deref()).or_else(|| group_site_icon(c, group))
}

pub(crate) fn strip_group_face(
    c: &Chrome,
    group: Option<&Arc<TabGroup>>,
    id: &GroupId,
    open: bool,
    side: f32,
) -> AnyElement {
    let shown = id.clone();
    if let Some(favicon) = group.and_then(|g| group_site_icon(c, g)) {
        return div()
            .debug_selector(move || format!("strip-group-site:{shown}"))
            .child(render_favicon(&favicon, side, c.p))
            .into_any_element();
    }
    let theme = &c.look.theme;
    let palette = folder_art::cached_palette(
        group_tint(group.and_then(|g| g.color)),
        c.look.dark,
        theme.power_up_hue(),
        c.state.settings.folder_style,
        &theme.window_tint,
    );
    div()
        .debug_selector(move || format!("strip-group-folder:{shown}:{open}"))
        .child(folder_art(
            row_id("strip-group-folder", id.as_str()),
            open,
            side,
            palette,
        ))
        .into_any_element()
}

pub(crate) fn folder_or_icon(
    c: &Chrome,
    id: &str,
    icon: Option<&str>,
    color: Option<GroupColor>,
    open: bool,
) -> AnyElement {
    folder_or_icon_ajar(c, id, icon, color, open, false)
}

pub(crate) fn folder_or_icon_ajar(
    c: &Chrome,
    id: &str,
    icon: Option<&str>,
    color: Option<GroupColor>,
    open: bool,
    ajar: bool,
) -> AnyElement {
    lead_or_folder(c, id, own_icon(c, icon), color, open, ajar)
}

pub(crate) fn group_folder_or_icon_ajar(
    c: &Chrome,
    group: &TabGroup,
    open: bool,
    ajar: bool,
) -> AnyElement {
    lead_or_folder(
        c,
        group.id.as_str(),
        group_lead(c, group),
        group.color,
        open,
        ajar,
    )
}

fn lead_or_folder(
    c: &Chrome,
    id: &str,
    lead: Option<Favicon>,
    color: Option<GroupColor>,
    open: bool,
    ajar: bool,
) -> AnyElement {
    if let Some(favicon) = lead {
        return render_favicon(&favicon, c.look.icon_points(sidebar::ROW_FAVICON), c.p);
    }
    sidebar_folder_ajar(
        row_id("group-folder", id),
        c.look,
        c.state.settings.folder_style,
        color,
        open,
        ajar,
    )
}

pub(crate) fn sidebar_folder(
    id: gpui::ElementId,
    look: &crate::look::Look,
    style: state::settings::FolderStyle,
    color: Option<GroupColor>,
    open: bool,
) -> AnyElement {
    sidebar_folder_ajar(id, look, style, color, open, false)
}

fn sidebar_folder_ajar(
    id: gpui::ElementId,
    look: &crate::look::Look,
    style: state::settings::FolderStyle,
    color: Option<GroupColor>,
    open: bool,
    ajar: bool,
) -> AnyElement {
    let theme = &look.theme;
    let profile_tint = theme.power_up_hue();
    let palette = folder_art::cached_palette(
        group_tint(color),
        look.dark,
        profile_tint,
        style,
        &theme.window_tint,
    );
    folder_art(id, open, look.icon_points(sidebar::ROW_FAVICON), palette)
        .ajar(ajar)
        .into_any_element()
}

pub(super) fn ghost_folder_art(
    c: &Chrome,
    group: &TabGroup,
) -> Option<crate::sidebar::drag::GhostArt> {
    if group.icon.as_deref().is_some_and(|i| has_own_icon(Some(i))) {
        return None;
    }
    let theme = &c.look.theme;
    let profile_tint = theme.power_up_hue();
    Some(crate::sidebar::drag::GhostArt::Folder {
        id: SharedString::from(format!("ghost-folder:{}", group.id)),
        side: c.look.icon_points(sidebar::ROW_FAVICON),
        palette: folder_art::cached_palette(
            group_tint(group.color),
            c.look.dark,
            profile_tint,
            c.state.settings.folder_style,
            &theme.window_tint,
        ),
    })
}

#[cfg(test)]
mod tests {
    use super::super::NO_GROUP_ICON;
    use super::*;

    #[test]
    fn a_group_without_its_own_icon_shows_the_folder_unless_asked_for_the_site_icon() {
        for icon in [None, Some(""), Some(NO_GROUP_ICON)] {
            assert_eq!(
                lead_of(icon, GroupIcon::Folder, true),
                Lead::Folder,
                "{icon:?}"
            );
            assert_eq!(
                lead_of(icon, GroupIcon::Site, true),
                Lead::SiteIcon,
                "{icon:?}"
            );
        }
        assert_eq!(
            lead_of(None, GroupIcon::Site, false),
            Lead::Folder,
            "a group with no tab has no site to show"
        );
    }

    #[test]
    fn an_icon_chosen_for_the_group_wins_over_both() {
        for setting in [GroupIcon::Folder, GroupIcon::Site] {
            assert_eq!(lead_of(Some("🚀"), setting, true), Lead::OwnIcon);
        }
    }
}
