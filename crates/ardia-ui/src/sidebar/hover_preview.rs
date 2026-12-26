use ardia_state::ids::WindowId;
use ardia_state::state::BrowserState;
use ardia_state::tabs::Tab;
use ardia_state::windows::WindowKind;
use ardia_theme::tokens::radius;
use gpui::{AnyElement, ImageSource, ObjectFit, Window, div, img, prelude::*};

use crate::host_data::HostTopics;
use crate::scale::px;
use crate::sidebar::{hover_card, row_look, strip_hover};
use crate::window::chrome::{Chrome, TabHoverCard};

const PREVIEW_HEIGHT: f32 = 135.0;

pub(crate) fn redraw_for_picture(
    topics: HostTopics,
    state: &BrowserState,
    window_id: &WindowId,
    window: &mut Window,
) {
    if topics.contains(HostTopics::PICTURES)
        && state.settings.previews_pages_on_tab_hover()
        && (hover_card::shown_tab(window_id.as_str()).is_some()
            || strip_hover::shown_tab(window_id.as_str()).is_some())
    {
        window.refresh();
    }
}

fn preview_allowed(tab: &Tab, window_kind: WindowKind, is_active: bool) -> bool {
    if is_active
        || window_kind == WindowKind::Incognito
        || tab.profile_id.is_incognito()
        || tab.page.is_asleep()
        || tab.is_unloaded()
        || tab.url.is_empty()
    {
        return false;
    }
    let url = tab.url.as_str();
    !(url.starts_with("ardia:") || url.starts_with("chrome:") || url.starts_with("about:"))
}

pub(super) fn card_body(c: &Chrome, tab: &Tab, icon_side: f32) -> gpui::Div {
    TabHoverCard::new(
        tab,
        c.favicon(tab),
        icon_side,
        c.state.settings.show_full_url_in_tab_hover_menu,
        &super::peek_backdrop::hover_card_look(c.look).p,
        c.state,
    )
    .body()
    .children(preview_of(c, tab))
}

fn preview_of(c: &Chrome, tab: &Tab) -> Option<AnyElement> {
    if !c.state.settings.previews_pages_on_tab_hover() {
        return None;
    }
    let window_kind = c.state.window(c.window.id.as_str())?.kind;
    if !preview_allowed(tab, window_kind, c.is_active(&tab.id)) {
        return None;
    }
    let picture = c.host.saved_tab_picture(&tab.id)?;
    let corner = (radius::card() - 4.0).max(6.0);
    Some(
        div()
            .debug_selector(|| "hover-card-preview".into())
            .w_full()
            .h(px(PREVIEW_HEIGHT))
            .mt(px(row_look::SPACE_M))
            .relative()
            .child(
                img(ImageSource::Render(picture))
                    .absolute()
                    .inset_0()
                    .size_full()
                    .rounded(px(corner))
                    .object_fit(ObjectFit::Cover),
            )
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .rounded(px(corner))
                    .border_1()
                    .border_color(c.p.pinned_resting_stroke),
            )
            .into_any_element(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use ardia_state::TabId;

    #[test]
    fn preview_allowed_skips_active_sleeping_internal_and_private_tabs() {
        let mut tab = Tab::new(
            TabId::new("t1"),
            WindowId::new("w1"),
            ardia_state::ids::ProfileId::new("default"),
            "https://example.com",
            0,
        );
        assert!(preview_allowed(&tab, WindowKind::Main, false));
        assert!(!preview_allowed(&tab, WindowKind::Main, true));
        assert!(!preview_allowed(&tab, WindowKind::Incognito, false));

        tab.url = "ardia://settings".into();
        assert!(!preview_allowed(&tab, WindowKind::Main, false));
        tab.url = "about:blank".into();
        assert!(!preview_allowed(&tab, WindowKind::Main, false));
        tab.url = "".into();
        assert!(!preview_allowed(&tab, WindowKind::Main, false));

        tab.url = "https://example.com".into();
        tab.page.kind = ardia_state::model::PageKind::Asleep;
        assert!(!preview_allowed(&tab, WindowKind::Main, false));

        tab.page.kind = ardia_state::model::PageKind::Loaded;
        tab.profile_id = ardia_state::ids::ProfileId::incognito(
            &WindowId::new("w1"),
            &ardia_state::ids::ProfileId::default_profile(),
        );
        assert!(!preview_allowed(&tab, WindowKind::Main, false));
    }
}
