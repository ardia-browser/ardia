use gpui::{Styled as _, div};
use state::shortcuts::Platform;
use theme::layout::toolbar;

use super::{
    CAPTION_COUNT, Control, MOST_CONTROLS, Metrics, Spot, caption_metrics_of, corner_controls_in,
    platform,
};
use crate::window::chrome::{Chrome, OutsideDrop as _};
use crate::window::layout::ChromeLayout;

pub const CORNER_INSET: f32 = theme::tokens::space::M;
pub const CORNER_GAP: f32 = theme::tokens::space::XS;
pub const TOOLBAR_BUTTON_WIDTH: f32 = 46.0;
pub const TOOLBAR_BUTTON_GLYPH: f32 = 12.0;
const NARROW_BUTTON_WIDTH: f32 = 28.0;
const TOOLBAR_ROOM: f32 = 220.0;
const SMALL_WINDOW_ROOM: f32 = 312.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CornerRow {
    pub metrics: Metrics,
    pub inset: f32,
    pub center: f32,
    pub fills_toolbar: bool,
}

impl CornerRow {
    pub fn of(layout: &ChromeLayout) -> CornerRow {
        CornerRow::at(layout, Spot::of(layout))
    }

    pub fn at(layout: &ChromeLayout, spot: Spot) -> CornerRow {
        let platform = platform();
        let bar = toolbar_bar(layout).filter(|_| {
            platform == Platform::Windows
                && matches!(spot, Spot::ToolbarSidebar | Spot::BareToolbar)
        });
        match bar {
            Some([top, height]) => {
                let button = toolbar_button_width(layout.card.w);
                CornerRow {
                    metrics: flush_metrics(button, height),
                    inset: 0.0,
                    center: top + height / 2.0,
                    fills_toolbar: true,
                }
            }
            None => CornerRow {
                metrics: caption_metrics_of(platform),
                inset: CORNER_INSET,
                center: layout.caption_corner.map_or(0.0, |corner| corner[1]),
                fills_toolbar: false,
            },
        }
    }

    fn width(&self, count: usize) -> f32 {
        self.metrics.button + count.saturating_sub(1) as f32 * self.metrics.pitch
    }

    pub fn first(&self, right: f32, count: usize) -> [f32; 2] {
        [
            right - self.inset - self.width(count) + self.metrics.button / 2.0,
            self.center,
        ]
    }

    pub fn room(&self, count: usize) -> f32 {
        if count == 0 {
            0.0
        } else {
            self.inset + self.width(count) + CORNER_GAP
        }
    }

    pub fn holds_menu(layout: &ChromeLayout) -> bool {
        platform() == Platform::Windows
            && layout.caption_corner.is_some()
            && corner_controls_in(layout, Platform::Windows, false, layout.window_frame)
                .contains(&Control::Menu)
    }

    pub fn toolbar_bottom(&self) -> Option<f32> {
        self.fills_toolbar
            .then_some(self.center + self.metrics.height / 2.0)
    }

    pub fn floor(layout: &ChromeLayout) -> f32 {
        let platform = platform();
        let count = if platform == Platform::Linux {
            MOST_CONTROLS
        } else {
            let frame = layout.window_frame.with_full_screen(false);
            corner_controls_in(layout, platform, false, frame)
                .len()
                .max(CAPTION_COUNT)
        };
        let row = CornerRow::of(layout);
        row.inset + row.width(count)
    }

    pub(super) fn close_radius(&self, layout: &ChromeLayout) -> f32 {
        if self.fills_toolbar && layout.caption_row <= 0.0 {
            layout.card_corners().top_right
        } else {
            self.metrics.radius
        }
    }
}

pub(super) fn flush_metrics(button: f32, height: f32) -> Metrics {
    Metrics {
        button,
        height,
        pitch: button,
        lead: 0.0,
        glyph: TOOLBAR_BUTTON_GLYPH,
        radius: 0.0,
    }
}

fn button_width(room: f32, count: usize) -> f32 {
    (room / count as f32).clamp(NARROW_BUTTON_WIDTH, TOOLBAR_BUTTON_WIDTH)
}

fn toolbar_button_width(card: f32) -> f32 {
    button_width(card - TOOLBAR_ROOM - CORNER_GAP, CAPTION_COUNT + 1)
}

pub(super) fn small_window_button_width(window: f32) -> f32 {
    button_width(window - SMALL_WINDOW_ROOM, CAPTION_COUNT)
}

fn toolbar_bar(layout: &ChromeLayout) -> Option<[f32; 2]> {
    let (top, height) = match layout.caption_corner {
        Some([_, center]) if layout.caption_row > 0.0 => {
            (center - layout.caption_row / 2.0, layout.caption_row)
        }
        _ if layout.peeked_row > 0.0 => return Some([layout.card.y, layout.peeked_row]),
        _ => (layout.card.y, layout.toolbar_row),
    };
    let shown = top + height <= layout.card.y + layout.toolbar + 0.25;
    (shown && height >= toolbar::COMPACT.height).then_some([top, height])
}

pub(super) fn corner_drop(c: &Chrome) -> gpui::Div {
    div()
        .absolute()
        .inset_0()
        .on_dropped_files(crate::window::file_drop::root_drop(
            &c.window.id,
            c.window.profile_id.is_incognito(),
            c.emit,
        ))
}

pub(super) fn windows_corner(spot: Spot, shown: &[Control]) -> Vec<Control> {
    match spot {
        Spot::ToolbarSidebar | Spot::BareToolbar if !shown.is_empty() => {
            [&[Control::Menu][..], shown].concat()
        }
        Spot::Bare => shown.to_vec(),
        _ => Vec::new(),
    }
}

impl ChromeLayout {
    pub(crate) fn settle_toolbar_row(&mut self, shown: f32, window: &state::WindowId) {
        let full = self.toolbar_row;
        let peeked = shown < full
            && self.caption_row <= 0.0
            && crate::content::auto_hide::with_motion(window, |motion| motion.peek);
        self.peeked_row = if peeked { full } else { 0.0 };
        self.toolbar_row = shown;
    }
}

#[cfg(test)]
mod tests {
    use super::super::{WindowFrame, corner_plate, draw_as, placement};
    use super::*;
    use crate::window::layout::{LayoutInput, chrome_layout};
    use state::model::EffectiveLayout;

    struct OnWindows;

    impl OnWindows {
        fn start() -> OnWindows {
            draw_as(Some(Platform::Windows));
            OnWindows
        }
    }

    impl Drop for OnWindows {
        fn drop(&mut self) {
            draw_as(None);
        }
    }

    fn toolbar_layout(compact: bool, dock: f32) -> ChromeLayout {
        chrome_layout(LayoutInput {
            compact,
            dock,
            ..LayoutInput::for_tests(EffectiveLayout::Sidebar)
        })
    }

    fn shown(layout: &ChromeLayout) -> Vec<Control> {
        corner_controls_in(layout, Platform::Windows, false, layout.window_frame)
    }

    #[test]
    fn windows_buttons_fill_the_toolbar_up_to_the_cards_top_right_corner() {
        let _windows = OnWindows::start();
        for compact in [false, true] {
            for dock in [0.0, 0.5, 1.0] {
                let layout = toolbar_layout(compact, dock);
                let case = format!("compact {compact}, dock {dock}");
                let shown = shown(&layout);
                assert_eq!(
                    shown,
                    [
                        Control::Menu,
                        Control::Minimize,
                        Control::Maximize,
                        Control::Close
                    ],
                    "{case}"
                );
                let row = CornerRow::of(&layout);
                let m = row.metrics;
                assert_eq!([m.button, m.pitch], [46.0, 46.0], "{case}");
                assert_eq!(m.height, toolbar::row(compact).height, "{case}");
                let first = row.first(layout.card.right(), shown.len());
                assert!((first[1] - m.height / 2.0 - layout.card.y).abs() < 0.01);
                let close_right = first[0] + 3.0 * m.pitch + m.button / 2.0;
                assert!((close_right - layout.card.right()).abs() < 0.01, "{case}");
                assert_eq!(corner_plate(&layout, shown.len()), None, "{case}");
            }
        }
    }

    #[test]
    fn a_hidden_toolbar_keeps_small_windows_buttons_on_a_plate_until_it_peeks() {
        let _windows = OnWindows::start();
        let window = state::WindowId::new("corner-row-peek");
        let mut hidden = toolbar_layout(false, 1.0);
        hidden.toolbar = crate::content::auto_hide::STRIP_HEIGHT;
        let mut peeked = hidden;
        hidden.settle_toolbar_row(hidden.toolbar, &window);
        assert!(!CornerRow::of(&hidden).fills_toolbar);
        assert!(corner_plate(&hidden, shown(&hidden).len()).is_some());
        assert_eq!(shown(&hidden).len(), 4, "every button stays in reach");

        crate::content::auto_hide::with_motion(&window, |motion| motion.peek = true);
        peeked.settle_toolbar_row(peeked.toolbar, &window);
        let row = CornerRow::of(&peeked);
        assert_eq!(row.metrics.height, toolbar::REGULAR.height);
        assert_eq!(corner_plate(&peeked, shown(&peeked).len()), None);
        crate::content::auto_hide::with_motion(&window, |motion| motion.peek = false);
    }

    #[test]
    fn windows_buttons_narrow_before_they_crowd_the_address_field() {
        assert_eq!(toolbar_button_width(1200.0), 46.0);
        assert_eq!(toolbar_button_width(408.0), 46.0);
        assert_eq!(toolbar_button_width(368.0), 36.0);
        assert_eq!(toolbar_button_width(200.0), 28.0);
    }

    #[test]
    fn full_screen_keeps_the_windows_menu_in_the_sidebar() {
        let full_screen = placement(
            Platform::Windows,
            Spot::ToolbarSidebar,
            false,
            WindowFrame::own(true),
        );
        assert_eq!(full_screen.spot, [Control::Menu]);
        assert!(full_screen.corner.is_empty());
    }

    #[test]
    fn linux_and_the_sidebar_address_layout_keep_their_own_corner_buttons() {
        let _windows = OnWindows::start();
        let field = chrome_layout(LayoutInput {
            dock: 0.0,
            ..LayoutInput::for_tests(EffectiveLayout::FieldSidebar)
        });
        assert_eq!(
            CornerRow::of(&field).metrics,
            caption_metrics_of(Platform::Windows)
        );
        draw_as(Some(Platform::Linux));
        assert_eq!(
            CornerRow::of(&toolbar_layout(false, 1.0)).metrics,
            caption_metrics_of(Platform::Linux)
        );
    }

    #[test]
    fn settings_and_little_windows_get_the_same_buttons_flush_to_their_top_right() {
        let _windows = OnWindows::start();
        for first_light in [
            theme::layout::lights::SETTINGS_CENTER,
            theme::layout::lights::LITTLE_ARDIA_CENTER,
        ] {
            let buttons = super::super::caption_buttons(first_light, false, WindowFrame::OWN);
            assert_eq!(buttons.leading(), 0.0);
            assert_eq!(buttons.trailing(), 3.0 * TOOLBAR_BUTTON_WIDTH);
            assert_eq!(buttons.within(900.0).trailing(), 138.0);
            let smallest = super::super::caption_buttons(first_light, false, WindowFrame::OWN);
            let width = theme::layout::LITTLE_ARDIA_MIN_SIZE[0];
            assert_eq!(smallest.within(width).trailing(), 108.0);
        }
    }

    #[gpui::test]
    fn a_click_on_the_windows_menu_button_opens_the_menu_below_the_window_buttons(
        cx: &mut gpui::TestAppContext,
    ) {
        use crate::msg::MenuTarget;
        let _windows = OnWindows::start();
        for compact in [false, true] {
            let browser = crate::tests::support::Browser::open_on(cx, Platform::Windows);
            browser.patch(
                cx,
                state::settings::SettingsPatch::new()
                    .set("addressBar", "toolbar")
                    .set("compactToolbar", compact),
            );
            browser.redraw(cx);
            let corner = browser.drawn(cx, "caption-corner");
            assert_eq!(
                browser.drawn(cx, "app-menu").size,
                browser.drawn(cx, "caption-minimize").size,
                "the menu button lights up as large as its neighbours"
            );
            browser.click(cx, "app-menu");
            let menu = browser.view(cx, |view| view.ui.menu.clone());
            assert!(
                matches!(menu, Some((MenuTarget::App, at)) if at.y > corner.bottom()),
                "compact {compact}: {menu:?} under {corner:?}"
            );
            let panel = browser.drawn(cx, "context-menu");
            let layout = browser.view(cx, |view| view.layout).unwrap();
            let scale = crate::scale::current();
            let inside = [
                layout.card.right() * scale - f32::from(panel.right()),
                f32::from(panel.top()) - (layout.card.y + layout.toolbar) * scale,
            ];
            let margin = CORNER_INSET * scale;
            assert!(
                inside.iter().all(|gap| (gap - margin).abs() < 1.0),
                "compact {compact}: {inside:?} from the page's top right corner"
            );
            browser.remove_window(cx);
        }
    }

    #[gpui::test]
    fn in_a_short_window_the_menu_scrolls_instead_of_covering_the_window_buttons(
        cx: &mut gpui::TestAppContext,
    ) {
        let _windows = OnWindows::start();
        let browser = crate::tests::support::Browser::open_on(cx, Platform::Windows);
        browser.patch(
            cx,
            state::settings::SettingsPatch::new().set("addressBar", "toolbar"),
        );
        browser
            .visual(cx)
            .simulate_resize(gpui::size(gpui::px(900.0), gpui::px(400.0)));
        browser.redraw(cx);
        browser.click(cx, "app-menu");
        let corner = browser.drawn(cx, "caption-corner");
        let panel = browser.drawn(cx, "context-menu");
        assert!(panel.top() > corner.bottom(), "{panel:?} under {corner:?}");
        assert!(
            panel.bottom() <= gpui::px(400.0),
            "{panel:?} fits the window"
        );
        browser.remove_window(cx);
    }

    #[test]
    fn a_wide_side_panel_leaves_every_button_of_a_hidden_toolbar_in_the_window() {
        let _windows = OnWindows::start();
        for shown_toolbar in [true, false] {
            let mut layout = toolbar_layout(false, 0.0);
            if !shown_toolbar {
                layout.toolbar = 0.0;
                layout.toolbar_row = 0.0;
            }
            layout.reserve_side_panel_room(layout.card.w + 100.0);
            let row = CornerRow::of(&layout);
            let corner = layout.caption_corner.unwrap();
            let first = row.first(corner[0], shown(&layout).len());
            assert_eq!(shown(&layout).len(), 4);
            assert!(
                first[0] - row.metrics.button / 2.0 >= 0.0,
                "toolbar {shown_toolbar}: {first:?}"
            );
        }
    }

    #[gpui::test]
    fn beside_a_right_sidebar_the_menu_ends_at_the_page_edge(cx: &mut gpui::TestAppContext) {
        let _windows = OnWindows::start();
        let _clock = crate::tests::support::SteppedClock::start();
        let browser = crate::tests::support::Browser::open_on(cx, Platform::Windows);
        for (key, value) in [("addressBar", "toolbar"), ("sidebarSide", "right")] {
            browser.patch(cx, state::settings::SettingsPatch::new().set(key, value));
        }
        browser.redraw(cx);
        browser.click(cx, "app-menu");
        let panel = browser.drawn(cx, "context-menu");
        let layout = browser.view(cx, |view| view.layout).unwrap();
        assert!(layout.card.right() + 100.0 < layout.width);
        let edge = (layout.card.right() - CORNER_INSET) * crate::scale::current();
        assert!(
            (f32::from(panel.right()) - edge).abs() < 1.0,
            "{panel:?} ends at {edge}"
        );
        for key in ["up", "up", "right"] {
            browser.keys(cx, key);
        }
        let help = browser.drawn(cx, "context-submenu");
        let overlap = f32::from(help.right() - panel.left());
        assert!((0.0..24.0).contains(&overlap), "{help:?} beside {panel:?}");

        browser.patch(
            cx,
            state::settings::SettingsPatch::new().set("hideToolbarWhileScrolling", true),
        );
        browser.host.scroll_toolbar_down(&browser.active());
        browser.redraw(cx);
        crate::sidebar::motion_clock::advance(crate::content::auto_hide::GLIDE);
        browser.redraw(cx);
        let hidden = browser.view(cx, |view| view.layout).unwrap();
        assert_eq!(CornerRow::of(&hidden).toolbar_bottom(), None);
        assert_eq!(
            browser.drawn(cx, "context-menu").right(),
            panel.right(),
            "the open menu stays put when the toolbar hides"
        );
        browser.remove_window(cx);
    }

    #[gpui::test]
    fn the_top_of_a_tall_replacement_menu_stays_in_reach(cx: &mut gpui::TestAppContext) {
        use crate::chrome_slots::{Composition, Contribution, SlotId, register};
        use gpui::{InteractiveElement as _, IntoElement as _, ParentElement as _};
        let _windows = OnWindows::start();
        let browser = crate::tests::support::Browser::open_on(cx, Platform::Windows);
        browser.patch(
            cx,
            state::settings::SettingsPatch::new().set("addressBar", "toolbar"),
        );
        browser
            .visual(cx)
            .simulate_resize(gpui::size(gpui::px(900.0), gpui::px(400.0)));
        browser.redraw(cx);
        let pressed = std::rc::Rc::new(std::cell::Cell::new(false));
        let press = pressed.clone();
        let _menu = cx.update(|cx| {
            register(
                Contribution::new(
                    "menu",
                    SlotId::MenusApp,
                    Composition::Replace,
                    move |_, _| {
                        let press = press.clone();
                        div()
                            .w(gpui::px(240.0))
                            .h(gpui::px(380.0))
                            .child(
                                div()
                                    .debug_selector(|| "first-control".into())
                                    .h(gpui::px(20.0))
                                    .on_mouse_down(gpui::MouseButton::Left, move |_, _, _| {
                                        press.set(true)
                                    }),
                            )
                            .into_any_element()
                    },
                ),
                cx,
            )
        });
        browser.click(cx, "app-menu");
        browser.click(cx, "first-control");
        assert!(pressed.get(), "the first control is clipped away");
        browser.remove_window(cx);
    }

    #[gpui::test]
    fn a_right_sidebar_keeps_its_rows_in_place_when_it_floats_on_windows(
        cx: &mut gpui::TestAppContext,
    ) {
        let _windows = OnWindows::start();
        let browser = crate::tests::support::Browser::open_on(cx, Platform::Windows);
        for (key, value) in [("addressBar", "toolbar"), ("sidebarSide", "right")] {
            browser.patch(cx, state::settings::SettingsPatch::new().set(key, value));
        }
        browser.redraw(cx);
        let header =
            |cx: &mut gpui::TestAppContext| browser.view(cx, |view| view.layout).unwrap().header;
        let docked = header(cx);
        crate::tests::support::float_the_sidebar(&browser, cx);
        assert!(browser.view(cx, |view| view.layout.unwrap().peek.is_some()));
        assert_eq!(header(cx), docked);
        browser.remove_window(cx);
    }

    #[gpui::test]
    fn the_sidebar_starts_at_the_top_on_windows_until_a_profile_name_needs_the_row(
        cx: &mut gpui::TestAppContext,
    ) {
        let _windows = OnWindows::start();
        let browser = crate::tests::support::Browser::open_on(cx, Platform::Windows);
        browser.patch(
            cx,
            state::settings::SettingsPatch::new().set("addressBar", "toolbar"),
        );
        browser.redraw(cx);
        let header =
            |cx: &mut gpui::TestAppContext| browser.view(cx, |view| view.layout).unwrap().header;
        assert_eq!(header(cx), theme::layout::sidebar::INSET);
        browser.act(
            cx,
            state::Action::CreateProfile {
                name: "Work".into(),
                color: None,
                icon: None,
            },
        );
        browser.redraw(cx);
        assert!(header(cx) > theme::layout::sidebar::INSET);
        let name = browser.drawn(cx, "profile-indicator");
        let tabs = browser.drawn(cx, "new-tab-row");
        assert!(
            (name.left() - tabs.left()).abs() < gpui::px(1.0),
            "{name:?} starts at the sidebar's edge like {tabs:?}"
        );
        assert!(name.bottom() <= tabs.top(), "{name:?} above {tabs:?}");
        browser.remove_window(cx);
    }

    #[gpui::test]
    fn settings_search_moves_up_beside_the_toolbar_on_windows(cx: &mut gpui::TestAppContext) {
        let _windows = OnWindows::start();
        let (_host, settings) = crate::tests::support::open_settings(cx);
        let mut visual = gpui::VisualTestContext::from_window(settings.into(), cx);
        let search = visual.debug_bounds("settings-search").unwrap();
        let toolbar = visual.debug_bounds("settings-toolbar").unwrap();
        assert!((search.center().y - toolbar.center().y).abs() < gpui::px(1.0));
    }
}
