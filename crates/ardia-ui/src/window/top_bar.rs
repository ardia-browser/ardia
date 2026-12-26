use std::collections::HashMap;
use std::rc::Rc;

use ardia_state::BrowserState;
use ardia_theme::RgbaColor;
use gpui::{AnyElement, Div, InteractiveElement, IntoElement, ParentElement, Styled, div};

use crate::look::Look;
use crate::primitives::theme_bridge::{hsla, theme_color};
use crate::scale::px;
use crate::window::layout::{ChromeLayout, Rect};
use crate::window::place_at::PlaceAt;

struct SiteLook {
    ground: RgbaColor,
    base: Look,
    look: Rc<Look>,
}

crate::window::forget::window_state! {
    static SITE_LOOKS: HashMap<String, SiteLook>;
}

fn site_look(window: &str, base: &Look, state: &BrowserState, ground: RgbaColor) -> Rc<Look> {
    SITE_LOOKS.with(|looks| {
        let mut looks = looks.borrow_mut();
        if let Some(kept) = looks
            .get(window)
            .filter(|kept| kept.ground == ground && kept.base.same(base))
        {
            return Rc::clone(&kept.look);
        }
        let look = Rc::new(base.on_site_ground(state, ground));
        looks.insert(
            window.to_owned(),
            SiteLook {
                ground,
                base: base.clone(),
                look: Rc::clone(&look),
            },
        );
        look
    })
}

pub(crate) fn rail_width(state: &BrowserState, window: &str) -> f32 {
    if state.collapses_to_rail(window) {
        ardia_theme::layout::SIDEBAR_RAIL_WIDTH
    } else {
        0.0
    }
}

pub(crate) struct SiteGround {
    pub(crate) look: Option<Rc<Look>>,
}

impl SiteGround {
    pub(crate) fn of(c: &crate::window::chrome::Chrome) -> SiteGround {
        let (window, state, look) = (c.window.id.as_str(), c.state.as_ref(), c.look);
        if !c.layout.top_bar() {
            return SiteGround { look: None };
        }
        let tint = c
            .active
            .and_then(|tab| crate::content::toolbar::chrome_site_tint(c, tab));
        let ground = tint
            .unwrap_or_else(|| theme_color(look.p.card).over(look.theme.window_tint[0].opaque()));
        SiteGround {
            look: Some(site_look(window, look, state, ground)),
        }
    }

    pub(crate) fn frame(&self, layout: &ChromeLayout) -> Option<Div> {
        let ground = self.look.as_ref().filter(|_| layout.top_bar())?;
        Some(
            div()
                .place_at(site_ground_rect(layout))
                .rounded(px(layout.page_corner_radius()))
                .continuous_corners()
                .bg(hsla(ground.theme.window_tint[0].opaque())),
        )
    }

    pub(crate) fn under_peek(
        &self,
        layout: &ChromeLayout,
        resting: Rect,
        panel: AnyElement,
    ) -> AnyElement {
        let bounds = site_ground_rect(layout);
        let panel = match self.look.as_ref().filter(|_| layout.rail.is_some()) {
            Some(ground) => {
                let radius = px(layout.page_corner_radius());
                let under = div()
                    .continuous_corners()
                    .place_at(within_ground(resting, bounds))
                    .bg(hsla(ground.theme.window_tint[0].opaque()));
                let under = if layout.trailing {
                    under.rounded_br(radius)
                } else {
                    under.rounded_bl(radius)
                };
                div()
                    .absolute()
                    .inset_0()
                    .child(under)
                    .child(panel)
                    .into_any_element()
            }
            None => panel,
        };
        match layout.peek_unveiled() {
            Some((_, shown)) => div()
                .overflow_hidden()
                .window_slice(
                    within_ground(shown, bounds),
                    layout.width,
                    layout.height,
                    panel,
                )
                .into_any_element(),
            None => panel,
        }
    }
}

pub(crate) fn round_beside_peek(page: Option<&gpui::NativeView>, layout: &ChromeLayout) {
    if let Some(page) = page.filter(|_| layout.top_bar() && layout.peek_unveiled().is_some()) {
        page.set_round_visible_clip(true);
    }
}

pub(crate) fn rail(c: &crate::window::chrome::Chrome) -> Option<AnyElement> {
    c.layout
        .rail
        .filter(|_| !c.layout.rail_handed_over())
        .map(|rect| crate::sidebar::icon_rail::rail(c, rect))
}

pub(crate) fn resting_peek(layout: &ChromeLayout, peek: Rect) -> Rect {
    layout.peek_unveiled().map_or(peek, |(rest, _)| rest)
}

pub(crate) fn peek_page_clip(layout: &ChromeLayout, beside: Option<Rect>) -> Option<Rect> {
    beside
        .filter(|_| layout.top_bar() && layout.peek_unveiled().is_some())
        .map(|beside| {
            let (page, room) = (layout.page(), ring_room(layout));
            let line = crate::content::toolbar::DIVIDER;
            let left = if beside.x > page.x - room {
                beside.x + line
            } else {
                page.x - room
            };
            let right = if beside.right() < page.right() + room {
                beside.right() - line
            } else {
                page.right() + room
            };
            Rect::new(
                left,
                page.y - room,
                (right - left).max(0.0),
                page.h + 2.0 * room,
            )
        })
}

fn ring_room(layout: &ChromeLayout) -> f32 {
    let framed = layout.frame.inset > 0.0;
    top_bar_ring_metrics(layout.frame.split_gap, framed).1
}

pub(crate) fn clip_page(layout: &ChromeLayout, clip: Rect, page: impl IntoElement) -> Div {
    let room = ring_room(layout);
    let corners = crate::content::web_slot::page_corners(layout);
    crate::content::slot_corners::SlotCorners::round(corners.top + room, corners.bottom + room)
        .shape(div())
        .overflow_hidden()
        .debug_selector(|| "top-bar-peek-page-clip".into())
        .window_slice(
            clip,
            layout.width,
            layout.height,
            div().absolute().inset_0().child(page),
        )
}

pub(crate) fn beside_rail_peek(layout: &ChromeLayout, chrome: AnyElement) -> AnyElement {
    let Some(beside) = layout
        .area_beside_peek()
        .filter(|_| layout.rail.is_some() && !layout.top_bar())
    else {
        return chrome;
    };
    div()
        .absolute()
        .top_0()
        .bottom_0()
        .left(px(beside.x))
        .w(px(beside.w))
        .overflow_hidden()
        .child(
            div()
                .absolute()
                .top_0()
                .left(px(-beside.x))
                .w(px(layout.width))
                .h(px(layout.height))
                .child(chrome),
        )
        .into_any_element()
}

fn within_ground(rect: Rect, ground: Rect) -> Rect {
    let (x, y) = (rect.x.max(ground.x), rect.y.max(ground.y));
    let right = rect.right().min(ground.right());
    let bottom = rect.bottom().min(ground.bottom());
    Rect::new(x, y, (right - x).max(0.0), (bottom - y).max(0.0))
}

fn site_ground_rect(layout: &ChromeLayout) -> Rect {
    let inset = layout.frame.inset;
    Rect::new(
        inset,
        inset,
        (layout.width - 2.0 * inset).max(0.0),
        (layout.height - 2.0 * inset).max(0.0),
    )
}

pub const TOP_BAR_FOCUS_RING_WIDTH: f32 = 1.5;

pub(crate) fn split_ring(
    c: &crate::window::chrome::Chrome,
    frame: crate::primitives::pane_frame::PaneFrame,
    tab: &ardia_state::TabId,
    pane: Rect,
) -> ((f32, f32), Rect) {
    let gap = c.layout.frame.split_gap;
    if !c.layout.top_bar() {
        return (
            crate::content::split_view::focus_ring_metrics(gap, frame.framed),
            pane,
        );
    }
    let lower_bar = c.state.tab(tab.as_str()).map_or(0.0, |shown| {
        let in_page = Rect::new(pane.x, pane.y - frame.toolbar, pane.w, pane.h);
        crate::content::toolbar::lower_pane_bar(c, shown, in_page)
    });
    (
        top_bar_ring_metrics(gap, frame.framed),
        web_page_of(pane, frame.toolbar, lower_bar),
    )
}

fn web_page_of(pane: Rect, toolbar: f32, lower_bar: f32) -> Rect {
    let top = if pane.y < toolbar {
        toolbar
    } else {
        pane.y + lower_bar
    };
    Rect::new(pane.x, top, pane.w, (pane.bottom() - top).max(0.0))
}

pub fn top_bar_ring_metrics(gap: f32, framed: bool) -> (f32, f32) {
    let width = if framed {
        TOP_BAR_FOCUS_RING_WIDTH.min(gap / 2.0)
    } else {
        TOP_BAR_FOCUS_RING_WIDTH
    };
    (width, width)
}

impl crate::window::browser_window::BrowserWindowView {
    pub(crate) fn rail_pressed(&mut self) {
        self.sidebar_edge.rail_dwell = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_open_rail_peek_stays_inside_the_framed_ground() {
        let ground = Rect::new(9.0, 9.0, 982.0, 682.0);
        let peek = Rect::new(9.0, 50.0, 240.0, 650.0);
        assert_eq!(
            within_ground(peek, ground),
            Rect::new(9.0, 50.0, 240.0, 641.0)
        );
        let right = Rect::new(760.0, 50.0, 240.0, 650.0);
        assert_eq!(
            within_ground(right, ground),
            Rect::new(760.0, 50.0, 231.0, 641.0)
        );
        let away = Rect::new(1200.0, 50.0, 240.0, 650.0);
        assert_eq!(within_ground(away, ground).w, 0.0);
    }

    #[test]
    fn a_site_look_is_built_once_per_ground_and_rebuilt_when_the_ground_changes() {
        let state = BrowserState::default();
        let base = Look::new(&state, "w", gpui::WindowAppearance::Dark);
        let red = RgbaColor::rgb8(200, 30, 30);
        let first = site_look("w", &base, &state, red);
        let again = site_look("w", &base, &state, red);
        assert!(Rc::ptr_eq(&first, &again));
        let blue = site_look("w", &base, &state, RgbaColor::rgb8(20, 40, 200));
        assert!(!Rc::ptr_eq(&first, &blue));
        assert_eq!(blue.theme.window_tint[0], RgbaColor::rgb8(20, 40, 200));
        assert_eq!(crate::window::forget::kept_named("w", "SITE_LOOKS"), 1);
        crate::window::forget::forget_registered("w");
        assert_eq!(crate::window::forget::kept_named("w", "SITE_LOOKS"), 0);
    }

    #[test]
    fn under_the_top_bar_the_focus_ring_hugs_the_page_with_a_thinner_line() {
        assert_eq!(super::top_bar_ring_metrics(9.0, true), (1.5, 1.5));
        assert_eq!(super::top_bar_ring_metrics(2.0, true), (1.0, 1.0));
        assert_eq!(super::top_bar_ring_metrics(0.0, false), (1.5, 1.5));
    }

    #[test]
    fn under_the_top_bar_the_focus_ring_wraps_only_the_web_page_of_any_pane() {
        use super::{Rect, web_page_of};
        let top = Rect::new(0.0, 0.0, 496.0, 650.0);
        assert_eq!(
            web_page_of(top, 50.0, 0.0),
            Rect::new(0.0, 50.0, 496.0, 600.0)
        );
        let lower = Rect::new(0.0, 355.0, 1000.0, 295.0);
        assert_eq!(
            web_page_of(lower, 50.0, 40.0),
            Rect::new(0.0, 395.0, 1000.0, 255.0)
        );
        assert_eq!(web_page_of(lower, 50.0, 0.0), lower);
    }
}
