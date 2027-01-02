use gpui::{AnyElement, App, IntoElement, ParentElement, Styled, Window, div, prelude::*};
use state::shortcuts::Platform;

use crate::window::caption_buttons::{
    CAPTION_ROW_HEIGHT, Metrics, WindowFrame, corner_in_strip, corner_metrics, platform,
    toolbar_corner_room, window_controls,
};
use crate::window::chrome::Chrome;
use crate::window::layout::ChromeLayout;
use crate::window::place_at::PlaceAt;

impl ChromeLayout {
    pub(crate) fn sidebar_alignment_height(&self, navigation: f32) -> f32 {
        (self.toolbar_row - self.caption_row).max(navigation)
    }

    pub(super) fn reserve_caption_row(&mut self, compact: bool, sidebar_toggle: bool) {
        if self.toolbar <= 0.0 || self.strip.is_some() {
            return;
        }
        let row = theme::layout::toolbar::row(compact);
        let navigation = row.icon_centers(sidebar_toggle)[3] + row.button / 2.0;
        let room = toolbar_corner_room(self, platform(), self.card.w);
        if room > 0.0
            && self.card.w < navigation + room
            && let Some(corner) = &mut self.caption_corner
        {
            self.caption_row = CAPTION_ROW_HEIGHT;
            corner[1] = self.card.y + self.toolbar + self.caption_row / 2.0;
            self.toolbar += self.caption_row;
            self.toolbar_row = self.toolbar;
        }
    }
}

struct CornerBar {
    top: f32,
    height: f32,
    fade: f32,
}

fn corner_bar(c: &Chrome) -> CornerBar {
    let navigation = theme::layout::toolbar::row(c.state.settings.compact_toolbar).height;
    let (offset, full) = if c.layout.caption_row > 0.0 {
        (navigation, c.layout.caption_row)
    } else {
        (0.0, navigation)
    };
    let shown = c.layout.toolbar_row - offset;
    let top = c.layout.card.y + offset;
    if c.layout.custom_bar || shown >= full - 0.25 {
        return CornerBar {
            top,
            height: shown,
            fade: 1.0,
        };
    }
    let (progress, peek) = crate::content::auto_hide::with_motion(&c.window.id, |motion| {
        (
            motion.progress(crate::sidebar::motion_clock::now()),
            motion.peek,
        )
    });
    if peek {
        CornerBar {
            top,
            height: full,
            fade: 1.0,
        }
    } else {
        CornerBar {
            top,
            height: shown,
            fade: crate::content::auto_hide::controls_fade(progress),
        }
    }
}

fn fit_on_bar(corner: [f32; 2], bar: &CornerBar, m: Metrics) -> Option<[f32; 2]> {
    if bar.fade <= 0.0 || bar.height < m.height {
        return None;
    }
    let highest = bar.top + m.height / 2.0;
    let lowest = (bar.top + bar.height - m.height / 2.0).max(highest);
    Some([corner[0], corner[1].clamp(highest, lowest)])
}

pub(crate) fn linux_corner_on_its_bar(c: &Chrome, corner: [f32; 2]) -> Option<([f32; 2], f32)> {
    if corner_in_strip(c.layout) {
        return Some((corner, 1.0));
    }
    let bar = corner_bar(c);
    fit_on_bar(corner, &bar, corner_metrics()).map(|corner| (corner, bar.fade))
}

pub(super) fn clip_strip_corner(c: &Chrome, group: gpui::Div) -> gpui::Div {
    div()
        .debug_selector(|| "caption-corner-clip".into())
        .place_at(c.layout.chrome_beside_card())
        .overflow_hidden()
        .child(group)
}

pub fn window_controls_beside_card(
    c: &Chrome,
    platform: Platform,
    maximized: bool,
    frame: WindowFrame,
    window: &mut Window,
    cx: &mut App,
) -> Option<AnyElement> {
    let uncovered = c.layout.chrome_beside_card();
    let controls = window_controls(
        c,
        platform,
        maximized,
        frame,
        [uncovered.x, uncovered.y],
        window,
        cx,
    );
    (!controls.is_empty()).then(|| {
        div()
            .debug_selector(|| "window-controls".into())
            .place_at(uncovered)
            .overflow_hidden()
            .children(controls)
            .into_any_element()
    })
}

pub fn corner_holds_captions(c: &Chrome, platform: Platform) -> bool {
    c.layout.caption_corner.is_some_and(|corner| {
        platform != Platform::Linux || linux_corner_on_its_bar(c, corner).is_some()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::window::caption_buttons::LINUX_METRICS;

    #[test]
    fn narrow_tiled_captions_clear_navigation_at_every_card_width() {
        use crate::window::caption_buttons::{
            CORNER_GAP, corner_controls_in, corner_first, corner_room, draw_as, panel_corner_room,
        };
        use crate::window::layout::{LayoutInput, chrome_layout};
        use state::model::EffectiveLayout;

        for platform in [Platform::Linux, Platform::Windows, Platform::Mac] {
            draw_as(Some(platform));
            for compact in [false, true] {
                let row = theme::layout::toolbar::row(compact);
                for toggle in [false, true] {
                    let end = row.icon_centers(toggle)[3] + row.button / 2.0;
                    for width in 140..=320 {
                        let mut layout = chrome_layout(LayoutInput {
                            width: width as f32,
                            inset: 0.0,
                            compact,
                            ..LayoutInput::for_tests(EffectiveLayout::Sidebar)
                        });
                        layout.reserve_caption_row(compact, toggle);
                        let count =
                            corner_controls_in(&layout, platform, false, layout.window_frame).len();
                        assert_eq!(panel_corner_room(&layout, platform), corner_room(count));
                        if layout.caption_row > 0.0 {
                            assert_eq!(toolbar_corner_room(&layout, platform, layout.card.w), 0.0);
                        }
                        if count == 0 {
                            assert_eq!(layout.toolbar, row.height);
                            continue;
                        }
                        let corner = layout.caption_corner.expect("window buttons");
                        let first = corner_first(corner, count);
                        let metrics = corner_metrics();
                        let beside = first[0] - metrics.button / 2.0 >= end + CORNER_GAP;
                        assert_eq!(
                            beside,
                            layout.caption_row == 0.0,
                            "{platform:?} {compact} {toggle} {width}"
                        );
                        assert!(beside || first[1] - metrics.height / 2.0 >= row.height);
                        assert!(corner[1] + metrics.height / 2.0 <= layout.page().y);
                        assert_eq!(layout.sidebar_alignment_height(row.height), row.height);
                    }
                }
            }
        }
        draw_as(None);
    }

    #[test]
    fn bookmarks_bar_does_not_shift_sidebar_alignment_or_lift() {
        use crate::sidebar::scroll_edge::list_edge_lift;
        use crate::window::layout::{AddressChrome, LayoutInput, chrome_layout};
        use state::model::EffectiveLayout;

        let row = theme::layout::toolbar::row(false).height;
        let base = chrome_layout(LayoutInput {
            width: 1200.0,
            height: 800.0,
            ..LayoutInput::for_tests(EffectiveLayout::Sidebar)
        });
        let mut with_bookmarks = base;
        with_bookmarks.toolbar += crate::bookmarks_bar::fit::HEIGHT;

        assert_eq!(
            with_bookmarks.sidebar_alignment_height(row),
            base.sidebar_alignment_height(row)
        );
        assert_eq!(
            list_edge_lift(&with_bookmarks, row),
            list_edge_lift(&base, row)
        );

        let toolbarless = chrome_layout(LayoutInput {
            width: 1200.0,
            height: 800.0,
            address: AddressChrome::Bare,
            ..LayoutInput::for_tests(EffectiveLayout::Sidebar)
        });
        let mut toolbarless_with_bookmarks = toolbarless;
        toolbarless_with_bookmarks.toolbar += crate::bookmarks_bar::fit::HEIGHT;

        assert_eq!(list_edge_lift(&toolbarless, row), 0.0);
        assert_eq!(list_edge_lift(&toolbarless_with_bookmarks, row), 0.0);
    }

    #[test]
    fn extra_bars_never_shift_sidebar_alignment_or_lift_across_platforms() {
        use crate::bookmarks_bar::fit::HEIGHT as BOOKMARKS_HEIGHT;
        use crate::media::share::SHARE_BAR_HEIGHT;
        use crate::sidebar::scroll_edge::list_edge_lift;
        use crate::window::caption_buttons::draw_as;
        use crate::window::layout::{AddressChrome, LayoutInput, chrome_layout};
        use state::model::EffectiveLayout;

        for platform in [Platform::Mac, Platform::Linux, Platform::Windows] {
            draw_as(Some(platform));
            for compact in [false, true] {
                let row = theme::layout::toolbar::row(compact).height;
                for width in [1200.0, 200.0] {
                    let mut base = chrome_layout(LayoutInput {
                        width,
                        height: 800.0,
                        inset: if width < 400.0 { 0.0 } else { 9.0 },
                        compact,
                        ..LayoutInput::for_tests(EffectiveLayout::Sidebar)
                    });
                    base.reserve_caption_row(compact, true);
                    for extra in [
                        BOOKMARKS_HEIGHT,
                        SHARE_BAR_HEIGHT,
                        BOOKMARKS_HEIGHT + SHARE_BAR_HEIGHT,
                    ] {
                        let mut with_bars = base;
                        with_bars.toolbar += extra;
                        assert_eq!(
                            with_bars.sidebar_alignment_height(row),
                            base.sidebar_alignment_height(row),
                            "{platform:?} compact={compact} width={width} extra={extra}"
                        );
                        assert_eq!(
                            list_edge_lift(&with_bars, row),
                            list_edge_lift(&base, row),
                            "{platform:?} compact={compact} width={width} extra={extra}"
                        );
                    }
                }
                for kind in [EffectiveLayout::TopStrip, EffectiveLayout::FieldSidebar] {
                    let mut layout = chrome_layout(LayoutInput {
                        width: 1200.0,
                        height: 800.0,
                        compact,
                        ..LayoutInput::for_tests(kind)
                    });
                    assert_eq!(list_edge_lift(&layout, row), 0.0, "{platform:?} {kind:?}");
                    layout.toolbar += BOOKMARKS_HEIGHT + SHARE_BAR_HEIGHT;
                    assert_eq!(list_edge_lift(&layout, row), 0.0, "{platform:?} {kind:?}");
                }
                let mut bare = chrome_layout(LayoutInput {
                    width: 1200.0,
                    height: 800.0,
                    compact,
                    address: AddressChrome::Bare,
                    ..LayoutInput::for_tests(EffectiveLayout::Sidebar)
                });
                assert_eq!(bare.toolbar_row, 0.0);
                assert_eq!(list_edge_lift(&bare, row), 0.0);
                bare.toolbar += BOOKMARKS_HEIGHT + SHARE_BAR_HEIGHT;
                assert_eq!(list_edge_lift(&bare, row), 0.0);
            }
        }
        draw_as(None);
    }

    #[test]
    fn linux_corner_buttons_fit_inside_their_bar_or_are_not_drawn() {
        let corner = [800.0, 30.2];
        let bar = |height: f32| CornerBar {
            top: 9.0,
            height,
            fade: 0.5,
        };
        for height in [28.0, 34.0, 41.0] {
            let [_, y] = fit_on_bar(corner, &bar(height), LINUX_METRICS).expect("drawn");
            assert!(
                y - LINUX_METRICS.height / 2.0 >= 9.0,
                "{height}: top stays in the bar"
            );
            assert!(
                y + LINUX_METRICS.height / 2.0 <= 9.0 + height,
                "{height}: bottom too"
            );
        }
        for height in [27.5, 23.2, 0.0] {
            assert_eq!(
                fit_on_bar(corner, &bar(height), LINUX_METRICS),
                None,
                "{height}"
            );
        }
        let below_a_top_rail = CornerBar {
            top: 9.0 + 220.0,
            ..bar(41.0)
        };
        let [_, y] = fit_on_bar(corner, &below_a_top_rail, LINUX_METRICS).expect("drawn");
        assert!(
            y - LINUX_METRICS.height / 2.0 >= below_a_top_rail.top,
            "a toolbar pushed down by a top rail takes its buttons with it: {y}"
        );
        assert_eq!(
            fit_on_bar(
                corner,
                &CornerBar {
                    fade: 0.0,
                    ..bar(41.0)
                },
                LINUX_METRICS
            ),
            None
        );
    }
}
