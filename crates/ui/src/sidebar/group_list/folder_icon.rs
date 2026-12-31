use gpui::{AnyElement, IntoElement, SharedString};
use state::groups::{GroupColor, TabGroup};
use theme::layout::sidebar;

use super::{branches, folder_art, group_tint, has_own_icon};
use crate::primitives::favicon::{favicon_of, render_favicon};
use crate::sidebar::row_look;
use crate::sidebar::tab_row::row_id;
use crate::window::chrome::Chrome;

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
    let side = c.look.icon_points(sidebar::ROW_FAVICON);
    if let Some(icon) = icon.filter(|i| has_own_icon(Some(i))) {
        let favicon = c.resolve_favicon(favicon_of("", None, Some(icon), ""), &c.window.profile_id);
        return render_favicon(&favicon, side, c.p);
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
    let line = row_look::quiet(c);
    let palette = if line {
        branches::folder_palette(c, group)
    } else {
        folder_art::cached_palette(
            group_tint(group.color),
            c.look.dark,
            c.look.theme.power_up_hue(),
            c.state.settings.folder_style,
            &c.look.theme.window_tint,
        )
    };
    Some(crate::sidebar::drag::GhostArt::Folder {
        id: SharedString::from(format!("ghost-folder:{}", group.id)),
        side: row_look::icon_size(c),
        palette,
        line,
    })
}
