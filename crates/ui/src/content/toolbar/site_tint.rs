use crate::scale::px;
use crate::window::chrome::Chrome;
use gpui::{InteractiveElement, ParentElement, Styled, div, prelude::FluentBuilder};
use state::tabs::Tab;

pub fn site_tint(
    state: &state::BrowserState,
    host: &dyn crate::host::UiHost,
    look: &crate::look::Look,
    tab: &Tab,
) -> Option<theme::RgbaColor> {
    if !state.settings.extend_website_color || tab.url.is_empty() {
        return None;
    }
    if host.reader_status(&tab.id).active {
        Some(crate::pages::reader::reader_ground(look.dark))
    } else {
        state::adaptive_dark::page_tint(state, tab, look.app_dark(state))
    }
    .filter(|color| color.a > 0.5)
}

pub fn chrome_site_tint(c: &Chrome, tab: &Tab) -> Option<theme::RgbaColor> {
    let split = c.state.split_of(tab.id.as_str()).is_some();
    chrome_takes_site_color(split, c.layout.top_bar())
        .then(|| site_tint(c.state, c.host.as_ref(), c.look, tab))
        .flatten()
}

fn chrome_takes_site_color(split: bool, top_bar: bool) -> bool {
    !(split && top_bar)
}

pub(super) fn top_bar_downloads(c: &Chrome, shown_here: bool) -> (Option<(f32, bool)>, f32) {
    let presence = shown_here.then(|| {
        crate::sidebar::header_room::downloads_presence(
            &c.window.id,
            crate::sidebar::header_room::DownloadsHome::Toolbar,
            crate::sidebar::header::has_downloads(c),
            crate::sidebar::motion_clock::still(),
        )
    });
    let slot = presence.map_or(0.0, |(shown, _)| {
        (crate::sidebar::update_button::GAP + crate::sidebar::header::DOWNLOADS_SIZE) * shown
    });
    (presence, slot)
}

pub(super) fn with_downloads<E: ParentElement + FluentBuilder>(
    controls: E,
    c: &Chrome,
    (presence, slot): (Option<(f32, bool)>, f32),
    [left, center]: [f32; 2],
) -> E {
    use crate::sidebar::header::{DOWNLOADS_SIZE, downloads_button};
    let Some((shown, running)) = presence else {
        return controls;
    };
    controls
        .child(crate::sidebar::strip_motion::frame_driver(running))
        .when(shown > 0.0, |controls| {
            controls.child(
                div()
                    .debug_selector(|| "toolbar-downloads".into())
                    .absolute()
                    .left(px(left))
                    .top(px(center - DOWNLOADS_SIZE / 2.0))
                    .child(crate::sidebar::header_room::downloads_slot(
                        downloads_button(c, crate::popovers::downloads::ButtonSpot::Toolbar),
                        shown,
                        slot / shown,
                    )),
            )
        })
}

#[cfg(test)]
mod tests {
    use super::chrome_takes_site_color;

    #[test]
    fn under_the_top_bar_a_split_keeps_the_chrome_off_any_one_sites_color() {
        assert!(!chrome_takes_site_color(true, true));
        assert!(chrome_takes_site_color(false, true));
        assert!(chrome_takes_site_color(true, false));
        assert!(chrome_takes_site_color(false, false));
    }
}
