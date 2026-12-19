use crate::primitives::a11y::Accessible;
use crate::primitives::controls::TabControl;
use crate::scale::px;
use ardia_theme::theme_look::{self, Metric, ProfileSwitcher, ProfileTitle};
use gpui::{
    AnyElement, App, ClickEvent, ElementId, FontWeight, Hsla, IntoElement, MouseButton,
    ParentElement, RenderOnce, SharedString, Stateful, Styled, Window, div, prelude::*,
};

use crate::msg::{MenuTarget, Msg};
use crate::primitives::icons::{Icon, icon};
use crate::window::chrome::Chrome;

pub const DOCK_MIN_GAP: f32 = 4.0;
pub const DOCK_RADIUS: f32 = 10.0;
pub const OVERFLOW_EDGE_OPACITY: f32 = 0.45;
pub const NEW_BUTTON: f32 = 32.0;
pub const NEW_BUTTON_GLYPH: f32 = 14.0;
pub const NEW_BUTTON_RADIUS: f32 = 10.0;
pub const NEW_BUTTON_GAP: f32 = 4.0;
pub const NEW_BUTTON_INK: f32 = 0.55;
pub const DOCK_IDLE_INK: f32 = 0.28;
pub const IDLE_EMOJI_OPACITY: [f32; 2] = [0.5, 0.35];
pub const TITLE_ROW_HEIGHT: f32 = 39.5;
pub const TITLE_ICON: f32 = 26.0;
pub const TITLE_ICON_X: f32 = 13.0;
pub const TITLE_TEXT_X: f32 = 44.5;
pub const TITLE_GLYPH: f32 = 16.0;
pub const TITLE_GAP_WITHOUT_DIVIDER: f32 = 3.5;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DockMetrics {
    pub width: f32,
    pub height: f32,
    pub pitch: f32,
    pub glyph: f32,
}

impl DockMetrics {
    pub const STOCK: DockMetrics = DockMetrics {
        width: 36.0,
        height: 34.0,
        pitch: 34.0,
        glyph: 13.0,
    };

    pub fn themed() -> DockMetrics {
        let tuned = |metric: Metric, stock: f32| theme_look::metric(metric).unwrap_or(stock);
        DockMetrics {
            width: tuned(Metric::ProfileDockWidth, Self::STOCK.width),
            height: tuned(Metric::ProfileDockHeight, Self::STOCK.height),
            pitch: tuned(Metric::ProfileDockPitch, Self::STOCK.pitch),
            glyph: tuned(Metric::ProfileDockGlyph, Self::STOCK.glyph),
        }
    }

    pub fn min_pitch(self) -> f32 {
        (self.glyph + 2.0 * DOCK_MIN_GAP).min(self.pitch)
    }
}

pub fn space_title_ink(c: &Chrome) -> Hsla {
    let roles = &c.look.theme.roles;
    if ardia_theme::theme_file::themed_role_for("spaceTitle", roles.dark) {
        crate::primitives::theme_bridge::hsla(roles.space_title)
    } else {
        c.p.text_secondary
    }
}

pub fn dock_emoji() -> Option<f32> {
    theme_look::metric(Metric::ProfileDockEmoji)
}

pub fn idle_emoji_opacity(icon: Option<&str>, dark: bool) -> f32 {
    let emoji = icon.is_some_and(|text| !text.trim().is_empty())
        && crate::icon_picker::symbols::icon_symbol(icon).is_none();
    if emoji && dock_emoji().is_some() {
        IDLE_EMOJI_OPACITY[usize::from(dark)]
    } else {
        1.0
    }
}

pub fn new_button_glyph() -> f32 {
    ardia_theme::layout::sidebar_text::new_button_glyph_or(NEW_BUTTON_GLYPH)
}

pub fn space_title_size() -> f32 {
    ardia_theme::layout::sidebar_text::space_title_or(13.0)
}

pub fn switcher() -> ProfileSwitcher {
    theme_look::layout_options().profile_switcher
}

pub fn dock_wanted() -> bool {
    switcher() == ProfileSwitcher::Icons
}

pub fn dots_forced() -> bool {
    switcher() == ProfileSwitcher::Dots
}

pub fn new_button_wanted() -> bool {
    theme_look::layout_options().footer_new_button
}

pub fn title_row_wanted() -> bool {
    theme_look::layout_options().profile_title == ProfileTitle::List
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DockFit {
    pub pitch: f32,
    pub first: usize,
    pub shown: usize,
}

impl DockFit {
    pub fn whole(self, count: usize) -> bool {
        self.first == 0 && self.shown == count
    }

    pub fn hides_before(self) -> bool {
        self.first > 0
    }

    pub fn hides_after(self, count: usize) -> bool {
        self.first + self.shown < count
    }

    pub fn width(self) -> f32 {
        self.pitch * self.shown as f32
    }
}

fn on_grid(value: f32, pixel: f32) -> f32 {
    if pixel > 0.0 {
        (value / pixel).floor() * pixel
    } else {
        value
    }
}

pub fn dock_fit(
    count: usize,
    active: Option<usize>,
    room: f32,
    metrics: DockMetrics,
    pixel: f32,
) -> DockFit {
    let room = room.max(0.0);
    if count == 0 {
        return DockFit {
            pitch: metrics.pitch,
            first: 0,
            shown: 0,
        };
    }
    if metrics.pitch * count as f32 <= room {
        return DockFit {
            pitch: metrics.pitch,
            first: 0,
            shown: count,
        };
    }
    let least = metrics.min_pitch();
    let squeezed = on_grid(room / count as f32, pixel);
    if squeezed >= least {
        return DockFit {
            pitch: squeezed,
            first: 0,
            shown: count,
        };
    }
    let shown = ((room / least).floor() as usize).clamp(1, count);
    let centre = active.unwrap_or(0).min(count - 1);
    let first = centre.saturating_sub(shown / 2).min(count - shown);
    DockFit {
        pitch: on_grid(room / shown as f32, pixel).max(least.min(room)),
        first,
        shown,
    }
}

pub fn dock_fit_following(
    count: usize,
    active: Option<usize>,
    position: f32,
    room: f32,
    metrics: DockMetrics,
    pixel: f32,
) -> DockFit {
    let fit = dock_fit(count, active, room, metrics, pixel);
    if count == 0 || !position.is_finite() {
        return fit;
    }
    let heading = position.round().clamp(0.0, (count - 1) as f32) as usize;
    if (fit.first..fit.first + fit.shown).contains(&heading) {
        fit
    } else {
        dock_fit(count, Some(heading), room, metrics, pixel)
    }
}

pub fn edge_opacity(index: usize, fit: DockFit, count: usize) -> f32 {
    let first_shown = index == fit.first && fit.hides_before();
    let last_shown = index + 1 == fit.first + fit.shown && fit.hides_after(count);
    if first_shown || last_shown {
        OVERFLOW_EDGE_OPACITY
    } else {
        1.0
    }
}

pub fn active_glyph_share(index: usize, position: f32) -> f32 {
    (1.0 - (index as f32 - position).abs()).clamp(0.0, 1.0)
}

pub fn dock_left(width: f32, row: f32, leading_room: f32, trailing_room: f32) -> f32 {
    let centred = (width - row) / 2.0;
    let latest = (width - trailing_room - row).max(leading_room);
    centred.clamp(leading_room.min(latest), latest)
}

pub fn dock_glyph(
    host: &dyn crate::host::UiHost,
    icon_name: Option<&str>,
    name: &str,
    metrics: DockMetrics,
    color: Hsla,
    emoji: Option<f32>,
) -> AnyElement {
    if let Some(symbol) = crate::icon_picker::symbols::icon_symbol(icon_name) {
        return crate::icon_picker::symbols::symbol(
            host,
            symbol,
            metrics.glyph,
            metrics.height,
            crate::icon_picker::symbols::SymbolWeight::Semibold,
            color,
        );
    }
    let own = icon_name.filter(|text| !text.trim().is_empty());
    let size = own.and(emoji).unwrap_or(metrics.glyph);
    let text = own.map_or_else(|| crate::profiles::badge_initial(name), str::to_owned);
    div()
        .flex()
        .items_center()
        .justify_center()
        .h(px(metrics.height))
        .text_size(px(size))
        .line_height(px(metrics.height))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(color)
        .child(SharedString::from(text))
        .into_any_element()
}

pub struct DockInks {
    pub idle: Hsla,
    pub active: Hsla,
    pub hover: Hsla,
    pub pressed: Hsla,
}

pub fn dock_inks(c: &Chrome) -> DockInks {
    DockInks {
        idle: c.p.mark.opacity(DOCK_IDLE_INK),
        active: crate::sidebar::space_look::space_icon_ink(c, &c.window.profile_id),
        hover: c.p.toolbar_hover,
        pressed: c.p.toolbar_pressed,
    }
}

pub fn plate(fill: Hsla, metrics: DockMetrics, pitch: f32) -> AnyElement {
    div()
        .absolute()
        .top_0()
        .left(px((pitch - metrics.width) / 2.0))
        .w(px(metrics.width))
        .h(px(metrics.height))
        .rounded(px(DOCK_RADIUS))
        .bg(fill)
        .into_any_element()
}

#[derive(IntoElement)]
pub struct KeyboardCell {
    id: ElementId,
    cell: Stateful<gpui::Div>,
    ring: Hsla,
    corner: f32,
}

impl KeyboardCell {
    pub fn new(id: ElementId, cell: Stateful<gpui::Div>, ring: Hsla, corner: f32) -> Self {
        KeyboardCell {
            id,
            cell,
            ring,
            corner,
        }
    }
}

impl RenderOnce for KeyboardCell {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let focus = crate::primitives::controls::keyboard_focus(&self.id, true, window, cx);
        let focused = focus.is_focused(window);
        self.cell
            .track_focus(&focus)
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            .on_key_down(|event: &gpui::KeyDownEvent, _, cx| {
                if crate::primitives::controls::presses_focused_button(&event.keystroke) {
                    cx.stop_propagation();
                }
            })
            .when(focused, |this| {
                this.child(crate::primitives::controls::focus_ring(
                    self.ring,
                    self.corner,
                    false,
                ))
            })
    }
}

pub fn new_button(c: &Chrome) -> AnyElement {
    let p = c.p;
    let ink = p.mark.opacity(NEW_BUTTON_INK);
    let emit = c.emit.clone();
    let hover = p.toolbar_hover;
    let pressed = p.toolbar_pressed;
    let cell = div()
        .id("footer-new")
        .debug_selector(|| "footer-new".into())
        .a11y_button("New")
        .relative()
        .flex_none()
        .size(px(NEW_BUTTON))
        .rounded(px(NEW_BUTTON_RADIUS))
        .flex()
        .items_center()
        .justify_center()
        .map(|this| TabControl::hover_wash(this, hover))
        .map(|this| TabControl::press_wash(this, pressed))
        .tooltip(crate::primitives::controls::tooltip("New".into(), p))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(move |event: &ClickEvent, window, cx| {
            cx.stop_propagation();
            emit.send(
                Msg::Menu(Some((MenuTarget::NewTab, event.position()))),
                window,
                cx,
            );
        })
        .child(icon(Icon::Plus, new_button_glyph(), ink));
    KeyboardCell::new(
        ElementId::Name("footer-new".into()),
        cell,
        p.form_accent,
        NEW_BUTTON_RADIUS,
    )
    .into_any_element()
}

pub fn new_button_room(c: &Chrome) -> f32 {
    if crate::sidebar::footer::new_button_shown(c) {
        crate::sidebar::header::footer_downloads_inset() + NEW_BUTTON + NEW_BUTTON_GAP
    } else {
        0.0
    }
}

pub fn title_row(c: &Chrome, profile: &ardia_state::ProfileId) -> Option<AnyElement> {
    let found = c.state.profile(profile.as_str())?;
    let name = SharedString::from(found.name.clone());
    let icon_name = found.switcher_icon().map(str::to_owned);
    let inset = ardia_theme::layout::sidebar::inset();
    let ink = crate::sidebar::space_look::space_icon_ink(c, profile);
    let metrics = DockMetrics {
        glyph: TITLE_GLYPH,
        height: TITLE_ICON,
        ..DockMetrics::STOCK
    };
    let menu_profile = profile.clone();
    let emit = c.emit.clone();
    Some(
        div()
            .id(SharedString::from(format!("profile-title:{profile}")))
            .debug_selector(|| "profile-title".into())
            .a11y(gpui::accesskit::Role::Heading, name.clone())
            .flex_none()
            .relative()
            .h(px(TITLE_ROW_HEIGHT))
            .on_mouse_down(MouseButton::Right, move |event, window, cx| {
                cx.stop_propagation();
                emit.send(
                    Msg::Menu(Some((
                        MenuTarget::ProfileItem(menu_profile.clone()),
                        event.position,
                    ))),
                    window,
                    cx,
                );
            })
            .child(
                div()
                    .absolute()
                    .top(px((TITLE_ROW_HEIGHT - TITLE_ICON) / 2.0))
                    .left(px(TITLE_ICON_X - inset))
                    .size(px(TITLE_ICON))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(dock_glyph(
                        c.host.as_ref(),
                        icon_name.as_deref(),
                        &found.name,
                        metrics,
                        ink,
                        None,
                    )),
            )
            .child(
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left(px(TITLE_TEXT_X - inset))
                    .right(px(inset))
                    .flex()
                    .items_center()
                    .overflow_hidden()
                    .text_size(px(c.points(space_title_size())))
                    .font_weight(FontWeight::BOLD)
                    .text_color(space_title_ink(c))
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .child(name),
            )
            .into_any_element(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const ARC: DockMetrics = DockMetrics::STOCK;

    #[test]
    fn an_idle_emoji_dims_only_when_the_theme_sizes_dock_emoji() {
        theme_look::set_thread_look(ardia_theme::theme_look::ThreadLook::Clear);
        assert_eq!(idle_emoji_opacity(Some("🏠"), false), 1.0);
        let mut problems = Vec::new();
        let look = theme_look::parse_look(
            "t.json",
            serde_json::json!({"metrics": {"profileDock": {"emoji": 12}}})
                .as_object()
                .expect("an object"),
            &mut problems,
        );
        theme_look::set_thread_look(ardia_theme::theme_look::ThreadLook::from_override(look));
        assert_eq!(dock_emoji(), Some(12.0));
        assert_eq!(idle_emoji_opacity(Some("🏠"), false), 0.5);
        assert_eq!(idle_emoji_opacity(Some("🏠"), true), 0.35);
        assert_eq!(idle_emoji_opacity(Some("symbol:airplane"), false), 1.0);
        assert_eq!(idle_emoji_opacity(None, true), 1.0);
        theme_look::set_thread_look(ardia_theme::theme_look::ThreadLook::Inherit);
    }

    #[test]
    fn a_few_spaces_sit_at_the_full_pitch() {
        let fit = dock_fit(3, Some(1), 120.0, ARC, 1.0);
        assert_eq!(
            fit,
            DockFit {
                pitch: 34.0,
                first: 0,
                shown: 3
            }
        );
        assert_eq!(fit.width(), 102.0);
        assert!(fit.whole(3));
    }

    #[test]
    fn more_spaces_squeeze_onto_whole_pixels_before_any_hide() {
        let fit = dock_fit(5, Some(0), 120.0, ARC, 1.0);
        assert_eq!(fit.pitch, 24.0);
        assert!(fit.whole(5));
        let retina = dock_fit(5, Some(0), 108.0, ARC, 0.5);
        assert_eq!(retina.pitch, 21.5);
        assert!(retina.whole(5));
    }

    #[test]
    fn many_spaces_show_a_window_around_the_active_one() {
        let fit = dock_fit(20, Some(10), 120.0, ARC, 1.0);
        assert_eq!(fit.shown, 5);
        assert_eq!(fit.first, 8);
        assert!(fit.hides_before() && fit.hides_after(20));
        assert!(fit.pitch >= ARC.min_pitch());
        assert!(fit.width() <= 120.0);
    }

    #[test]
    fn the_window_stops_at_either_end() {
        assert_eq!(dock_fit(20, Some(0), 120.0, ARC, 1.0).first, 0);
        assert_eq!(dock_fit(20, Some(19), 120.0, ARC, 1.0).first, 15);
        assert_eq!(dock_fit(20, None, 120.0, ARC, 1.0).first, 0);
        assert_eq!(dock_fit(20, Some(99), 120.0, ARC, 1.0).first, 15);
    }

    #[test]
    fn a_tiny_room_still_shows_the_active_space() {
        let fit = dock_fit(9, Some(4), 5.0, ARC, 1.0);
        assert_eq!((fit.first, fit.shown), (4, 1));
        let none = dock_fit(9, Some(4), -10.0, ARC, 1.0);
        assert_eq!(none.shown, 1);
        assert_eq!(dock_fit(0, None, 100.0, ARC, 1.0).shown, 0);
    }

    #[test]
    fn a_swipe_past_the_shown_window_brings_its_heading_into_view() {
        let resting = dock_fit_following(20, Some(10), 10.0, 120.0, ARC, 1.0);
        assert_eq!(resting, dock_fit(20, Some(10), 120.0, ARC, 1.0));
        let inside = dock_fit_following(20, Some(10), 11.4, 120.0, ARC, 1.0);
        assert_eq!(inside.first, resting.first);
        let past = dock_fit_following(20, Some(10), 12.6, 120.0, ARC, 1.0);
        assert!((past.first..past.first + past.shown).contains(&13));
        let before_first = dock_fit_following(20, Some(0), -0.8, 120.0, ARC, 1.0);
        assert_eq!(before_first.first, 0);
        let whole = dock_fit_following(3, Some(0), 2.0, 200.0, ARC, 1.0);
        assert!(whole.whole(3));
        let lost = dock_fit_following(20, Some(10), f32::NAN, 120.0, ARC, 1.0);
        assert_eq!(lost, resting);
    }

    #[test]
    fn only_cut_ends_fade() {
        let fit = dock_fit(20, Some(10), 120.0, ARC, 1.0);
        assert_eq!(edge_opacity(8, fit, 20), OVERFLOW_EDGE_OPACITY);
        assert_eq!(edge_opacity(12, fit, 20), OVERFLOW_EDGE_OPACITY);
        assert_eq!(edge_opacity(10, fit, 20), 1.0);
        let whole = dock_fit(3, Some(0), 200.0, ARC, 1.0);
        assert_eq!(edge_opacity(0, whole, 3), 1.0);
        assert_eq!(edge_opacity(2, whole, 3), 1.0);
    }

    #[test]
    fn the_active_colour_follows_the_pager() {
        assert_eq!(active_glyph_share(2, 2.0), 1.0);
        assert_eq!(active_glyph_share(2, 1.5), 0.5);
        assert_eq!(active_glyph_share(3, 1.5), 0.0);
        assert_eq!(active_glyph_share(0, -0.25), 0.75);
    }

    #[test]
    fn the_dock_centres_in_the_sidebar_and_clears_both_buttons() {
        assert_eq!(dock_left(228.0, 102.0, 43.0, 44.0), 63.0);
        assert_eq!(dock_left(228.0, 136.0, 43.0, 44.0), 46.0);
        assert_eq!(dock_left(228.0, 60.0, 8.0, 8.0), 84.0);
        assert_eq!(dock_left(160.0, 100.0, 43.0, 44.0), 43.0);
    }

    #[test]
    fn stock_dock_matches_the_measured_pitch_and_overlap() {
        assert_eq!(ARC.pitch, 34.0);
        assert_eq!(ARC.width - ARC.pitch, 2.0);
        assert_eq!(ARC.min_pitch(), 21.0);
    }

    #[test]
    fn with_no_theme_the_dock_stays_off() {
        ardia_theme::theme_look::set_thread_look(ardia_theme::theme_look::ThreadLook::Clear);
        let stock = (
            dock_wanted(),
            dots_forced(),
            new_button_wanted(),
            title_row_wanted(),
            DockMetrics::themed(),
        );
        ardia_theme::theme_look::set_thread_look(ardia_theme::theme_look::ThreadLook::Inherit);
        assert_eq!(stock, (false, false, false, false, DockMetrics::STOCK));
    }

    mod in_window {
        use ardia_state::{Action, ProfileId};
        use gpui::TestAppContext;

        use crate::tests::support::Browser;

        struct ThreadLook;

        impl Drop for ThreadLook {
            fn drop(&mut self) {
                ardia_theme::theme_look::set_thread_look(
                    ardia_theme::theme_look::ThreadLook::Inherit,
                );
            }
        }

        fn wear(doc: serde_json::Value) -> ThreadLook {
            let mut problems = Vec::new();
            let look = ardia_theme::theme_look::parse_look(
                "t.json",
                doc.as_object().expect("an object"),
                &mut problems,
            );
            assert!(problems.is_empty(), "{problems:?}");
            ardia_theme::theme_look::set_thread_look(
                ardia_theme::theme_look::ThreadLook::from_override(look),
            );
            ThreadLook
        }

        fn docked_look() -> ThreadLook {
            wear(serde_json::json!({
                "layout": {
                    "profileSwitcher": "icons",
                    "footerNewButton": true,
                    "profileTitle": "list"
                },
                "metrics": {
                    "profileDock": {"width": 36, "height": 34, "pitch": 34, "glyph": 13}
                }
            }))
        }

        fn with_spaces(cx: &mut TestAppContext, names: &[&str]) -> Browser {
            let browser = Browser::open(cx);
            for name in names {
                browser.act(
                    cx,
                    Action::CreateProfile {
                        name: (*name).into(),
                        color: Some(ardia_theme::ProfileColor::Blue),
                        icon: None,
                    },
                );
            }
            browser.redraw(cx);
            browser
        }

        fn cell(
            browser: &Browser,
            cx: &mut TestAppContext,
            id: &ProfileId,
        ) -> Option<gpui::Bounds<gpui::Pixels>> {
            let selector: &'static str = Box::leak(format!("profile-dot:{id}").into_boxed_str());
            browser.bounds(cx, selector)
        }

        #[gpui::test]
        fn with_no_theme_the_footer_keeps_its_dots_and_no_new_button(cx: &mut TestAppContext) {
            let browser = with_spaces(cx, &["Work"]);
            let order = browser.state().profile_order.clone();
            for id in order.iter() {
                let bounds = cell(&browser, cx, id).expect("a dot for every space");
                assert_eq!(
                    f32::from(bounds.size.width),
                    crate::sidebar::footer::switcher_cell(false)
                );
            }
            assert!(browser.bounds(cx, "footer-new").is_none());
            assert!(browser.bounds(cx, "profile-dock-mark").is_none());
            assert!(browser.bounds(cx, "profile-title").is_none());
        }

        #[gpui::test]
        fn an_icon_dock_spaces_its_items_at_the_themed_pitch(cx: &mut TestAppContext) {
            let browser = with_spaces(cx, &["Work", "Home"]);
            let _look = docked_look();
            browser.redraw(cx);
            let order = browser.state().profile_order.clone();
            let cells: Vec<_> = order
                .iter()
                .map(|id| cell(&browser, cx, id).expect("a dock item for every space"))
                .collect();
            for pair in cells.windows(2) {
                let pitch = f32::from(pair[1].left() - pair[0].left());
                assert!((pitch - 34.0).abs() < 0.5, "pitch {pitch}");
            }
            assert!(browser.bounds(cx, "profile-dock-mark").is_some());
            let sidebar = browser.bounds(cx, "sidebar").expect("the sidebar");
            let new = browser.bounds(cx, "footer-new").expect("the New button");
            assert_eq!(f32::from(new.size.width), super::NEW_BUTTON);
            let right = f32::from(sidebar.right() - new.right());
            assert!(
                (right - ardia_theme::layout::sidebar::inset()).abs() < 0.5,
                "the New button sits {right} from the edge"
            );
            let last = cells.last().expect("cells");
            assert!(
                last.right() <= new.left(),
                "the dock runs under the New button"
            );
        }

        #[gpui::test]
        fn a_single_space_still_shows_its_dock_item(cx: &mut TestAppContext) {
            let browser = Browser::open(cx);
            let _look = docked_look();
            browser.redraw(cx);
            let order = browser.state().profile_order.clone();
            assert_eq!(order.len(), 1);
            assert!(cell(&browser, cx, &order[0]).is_some());
        }

        #[gpui::test]
        fn clicking_a_dock_item_switches_to_its_space(cx: &mut TestAppContext) {
            let browser = with_spaces(cx, &["Work"]);
            let _look = docked_look();
            browser.redraw(cx);
            let order = browser.state().profile_order.clone();
            let target = order
                .iter()
                .find(|id| {
                    browser
                        .state()
                        .window(browser.window.as_str())
                        .is_some_and(|w| w.profile_id != **id)
                })
                .expect("another space")
                .clone();
            let selector: &'static str =
                Box::leak(format!("profile-dot:{target}").into_boxed_str());
            browser.click(cx, selector);
            browser.settle_rows(cx);
            let shown = browser
                .state()
                .window(browser.window.as_str())
                .map(|w| w.profile_id.clone());
            assert_eq!(shown, Some(target));
        }

        #[gpui::test]
        fn many_spaces_fit_inside_the_footer(cx: &mut TestAppContext) {
            let names: Vec<String> = (0..24).map(|n| format!("Space {n}")).collect();
            let refs: Vec<&str> = names.iter().map(String::as_str).collect();
            let browser = with_spaces(cx, &refs);
            let _look = docked_look();
            browser.redraw(cx);
            let sidebar = browser.bounds(cx, "sidebar").expect("the sidebar");
            let new = browser.bounds(cx, "footer-new").expect("the New button");
            let order = browser.state().profile_order.clone();
            let shown: Vec<_> = order
                .iter()
                .filter_map(|id| cell(&browser, cx, id))
                .collect();
            assert!(!shown.is_empty() && shown.len() < order.len());
            for bounds in &shown {
                assert!(bounds.left() >= sidebar.left() && bounds.right() <= new.left());
            }
            let active = browser
                .state()
                .window(browser.window.as_str())
                .map(|w| w.profile_id.clone())
                .expect("a space");
            assert!(
                cell(&browser, cx, &active).is_some(),
                "the current space stays in view"
            );
        }

        #[gpui::test]
        fn themed_sidebar_metrics_move_the_field_and_header_buttons(cx: &mut TestAppContext) {
            let browser = Browser::open(cx);
            browser.act(
                cx,
                Action::UpdateSettings {
                    patch: ardia_state::settings::SettingsPatch::new().set("addressBar", "sidebar"),
                    from_sync: false,
                },
            );
            browser.redraw(cx);
            let sidebar = browser.bounds(cx, "sidebar").expect("the sidebar");
            let stock = browser.bounds(cx, "arc-address").expect("the field");
            assert_eq!(f32::from(stock.size.height), 34.0);
            assert_eq!(f32::from(stock.left() - sidebar.left()), 9.0);
            let _look = wear(serde_json::json!({
                "metrics": {"sidebarInset": 8, "fieldHeight": 36}
            }));
            browser.redraw(cx);
            let themed = browser.bounds(cx, "arc-address").expect("the field");
            assert_eq!(f32::from(themed.size.height), 36.0);
            assert_eq!(f32::from(themed.left() - sidebar.left()), 8.0);
            assert_eq!(f32::from(sidebar.right() - themed.right()), 8.0);
        }

        #[gpui::test]
        fn a_listed_title_names_the_space_above_its_tabs(cx: &mut TestAppContext) {
            let browser = Browser::open(cx);
            browser.act(
                cx,
                Action::UpdateSettings {
                    patch: ardia_state::settings::SettingsPatch::new().set("addressBar", "sidebar"),
                    from_sync: false,
                },
            );
            browser.redraw(cx);
            assert!(browser.bounds(cx, "profile-title").is_none());
            let _look = docked_look();
            browser.redraw(cx);
            let title = browser
                .bounds(cx, "profile-title")
                .expect("the space title row");
            let row = browser.bounds(cx, "new-tab-row").expect("the New Tab row");
            assert_eq!(f32::from(title.size.height), super::TITLE_ROW_HEIGHT);
            assert!(title.bottom() <= row.top());
            match browser.bounds(cx, "clear-divider") {
                None => assert_eq!(
                    f32::from(row.top() - title.bottom()),
                    super::TITLE_GAP_WITHOUT_DIVIDER
                ),
                Some(divider) => assert_eq!(divider.top(), title.bottom()),
            }
        }

        #[gpui::test]
        fn a_vivid_space_icon_takes_the_space_hue_and_muted_keeps_the_name_colour(
            cx: &mut TestAppContext,
        ) {
            let browser = Browser::open(cx);
            browser.redraw(cx);
            let profile = browser
                .state()
                .window(browser.window.as_str())
                .map(|w| w.profile_id.clone())
                .expect("a space");
            let found = browser
                .state()
                .profile(profile.as_str())
                .map(|p| p.look().color)
                .expect("the space");
            let look = ardia_theme::ProfileLook {
                color: found,
                theme: None,
            };
            assert!(!crate::sidebar::space_look::vivid_space_icon());
            let muted = ardia_theme::profile_icon_color(look, false, false);
            assert_eq!(muted, ardia_theme::profile_name_color(look, false));
            let _look = wear(serde_json::json!({"layout": {"spaceIcon": "vivid"}}));
            assert!(crate::sidebar::space_look::vivid_space_icon());
        }

        #[gpui::test]
        fn with_no_theme_the_field_and_divider_keep_todays_look(cx: &mut TestAppContext) {
            let browser = Browser::open(cx);
            browser.act(
                cx,
                Action::UpdateSettings {
                    patch: ardia_state::settings::SettingsPatch::new().set("addressBar", "sidebar"),
                    from_sync: false,
                },
            );
            browser.new_tab(cx, "https://a.test/");
            browser.new_tab(cx, "https://b.test/");
            browser.settle_rows(cx);
            browser.redraw(cx);
            let line = browser
                .bounds(cx, "clear-divider-line")
                .expect("the divider line");
            assert_eq!(f32::from(line.size.height), 1.0);
            let space = crate::sidebar::space_look::field_host_ink(
                crate::sidebar::space_look::quiet_field_host(),
                gpui::black(),
                gpui::white(),
            );
            assert_eq!(space, (gpui::FontWeight::MEDIUM, gpui::black()));
            assert_eq!(
                crate::sidebar::space_look::field_text_left(),
                crate::sidebar::FIELD_TEXT_ALONE
            );
            for roles in [&ardia_theme::tokens::LIGHT, &ardia_theme::tokens::DARK] {
                assert!(
                    crate::sidebar::space_look::tile_shadow(
                        crate::sidebar::space_look::selected_tile_shadow(roles)
                    )
                    .is_none()
                );
            }
            assert!(!crate::sidebar::space_look::solid_space_divider());
            assert!(browser.bounds(cx, "profile-title").is_none());
        }
    }
}
