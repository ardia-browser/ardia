use gpui::{Bounds, Pixels, ScrollDelta, ScrollEvent, TestAppContext, point, px};
use state::settings::SettingsPatch;
use state::{Action, TabId};

use super::support::{Browser, SteppedClock, float_the_sidebar};
use super::theme_layout::wear;
use crate::UiHost;
use crate::content::auto_hide::{GLIDE, STRIP_HEIGHT};
use crate::scale::points;
use crate::sidebar::scroll_edge;
use crate::window::layout::ChromeLayout;

#[derive(Clone, Copy, Debug)]
enum FieldHidden {
    Minimalism,
    Theme,
}

#[derive(Clone, Copy, Debug)]
enum Placement {
    Docked,
    Floating,
}

fn open_with_overflowing_tabs(cx: &mut TestAppContext) -> Browser {
    for window in cx.update(|cx| cx.windows()) {
        let _ = window.update(cx, |_, window, _| window.remove_window());
    }
    cx.run_until_parked();
    let browser = Browser::open(cx);
    let first = browser.active();
    let _: Vec<TabId> = (0..40)
        .map(|i| browser.new_tab(cx, &format!("https://overflow{i}.test/")))
        .collect();
    browser.activate_tab(cx, &first);
    browser
}

fn set(browser: &Browser, cx: &mut TestAppContext, patch: SettingsPatch) {
    browser.act(
        cx,
        Action::UpdateSettings {
            patch,
            from_sync: false,
        },
    );
}

fn settle(browser: &Browser, cx: &mut TestAppContext) {
    browser.redraw(cx);
    browser.settle_rows(cx);
    browser.redraw(cx);
}

fn layout(browser: &Browser, cx: &mut TestAppContext) -> ChromeLayout {
    browser.view(cx, |view| view.layout.expect("a layout"))
}

fn scroll_the_list(browser: &Browser, cx: &mut TestAppContext) -> Bounds<Pixels> {
    let list = browser.drawn(cx, "sidebar-list");
    let mut visual = browser.visual(cx);
    visual.simulate_event(ScrollEvent {
        position: list.center(),
        delta: ScrollDelta::Pixels(point(px(0.), px(-240.))),
        ..Default::default()
    });
    visual.run_until_parked();
    browser.redraw(cx);
    browser.redraw(cx);
    let profile = browser.profile();
    let handle = scroll_edge::handle(&format!("{}:{profile}", browser.window.as_str()));
    assert!(
        scroll_edge::scrolled_past_top(-points(handle.offset().y)),
        "the wheel scrolls the list"
    );
    browser.drawn(cx, "sidebar-list")
}

fn assert_field_list_clips_below_the_header(
    cx: &mut TestAppContext,
    hidden: FieldHidden,
    placement: Placement,
    side: &str,
    appearance: &str,
) {
    let case = format!("{hidden:?} {placement:?} {side} {appearance}");
    let browser = open_with_overflowing_tabs(cx);
    let _look = match hidden {
        FieldHidden::Minimalism => {
            set(
                &browser,
                cx,
                SettingsPatch::new().set("minimalismMode", true),
            );
            None
        }
        FieldHidden::Theme => {
            set(
                &browser,
                cx,
                SettingsPatch::new().set("addressBar", "sidebar"),
            );
            Some(wear(
                serde_json::json!({"layout": {"hide": ["addressField"]}}),
            ))
        }
    };
    set(
        &browser,
        cx,
        SettingsPatch::new()
            .set("sidebarSide", side)
            .set("appearance", appearance),
    );
    settle(&browser, cx);
    if matches!(placement, Placement::Floating) {
        float_the_sidebar(&browser, cx);
        settle(&browser, cx);
    }
    let chrome = layout(&browser, cx);
    assert_eq!(
        chrome.layout,
        state::model::EffectiveLayout::FieldSidebar,
        "{case}"
    );
    assert!(!chrome.sidebar_field, "{case}: the field row is hidden");
    assert_eq!(chrome.toolbar, 0.0, "{case}: no toolbar above the page");
    let sidebar = match placement {
        Placement::Docked => browser.bounds(cx, "sidebar"),
        Placement::Floating => browser.bounds(cx, "peek-sidebar"),
    }
    .unwrap_or_else(|| panic!("{case}: the sidebar"));
    let list = scroll_the_list(&browser, cx);
    let header_bottom = points(sidebar.top()) + chrome.header;
    assert!(
        points(list.top()) >= header_bottom - 0.5,
        "{case}: the scrolled list clips at {:?}, inside the {}pt header ending at {header_bottom}",
        list.top(),
        chrome.header
    );
    if let Some([_, lights_y]) = chrome.lights {
        assert!(
            points(list.top()) > lights_y,
            "{case}: the scrolled list clips at {:?}, under the traffic lights at {lights_y}",
            list.top()
        );
    }
}

#[gpui::test]
fn a_minimal_field_sidebar_clips_scrolled_rows_below_its_header(cx: &mut TestAppContext) {
    for (placement, side, appearance) in [
        (Placement::Docked, "left", "light"),
        (Placement::Docked, "right", "dark"),
        (Placement::Floating, "left", "dark"),
        (Placement::Floating, "right", "light"),
    ] {
        assert_field_list_clips_below_the_header(
            cx,
            FieldHidden::Minimalism,
            placement,
            side,
            appearance,
        );
    }
}

#[gpui::test]
fn a_sidebar_whose_theme_hides_the_field_clips_scrolled_rows_below_its_header(
    cx: &mut TestAppContext,
) {
    for (placement, side, appearance) in [
        (Placement::Docked, "left", "dark"),
        (Placement::Docked, "right", "light"),
        (Placement::Floating, "left", "light"),
        (Placement::Floating, "right", "dark"),
    ] {
        assert_field_list_clips_below_the_header(
            cx,
            FieldHidden::Theme,
            placement,
            side,
            appearance,
        );
    }
}

#[gpui::test]
fn a_sidebar_with_toolbar_lifts_its_scrolled_list_to_the_full_toolbar_line(
    cx: &mut TestAppContext,
) {
    let _platform = super::support::DrawnPlatform::with_a_row_above_the_tabs(cx);
    let _clock = SteppedClock::start();
    for compact in [false, true] {
        let browser = open_with_overflowing_tabs(cx);
        set(
            &browser,
            cx,
            SettingsPatch::new()
                .set("hideToolbarWhileScrolling", true)
                .set("compactToolbar", compact),
        );
        settle(&browser, cx);
        let full = layout(&browser, cx);
        assert_eq!(
            full.layout,
            state::model::EffectiveLayout::Sidebar,
            "compact {compact}"
        );
        assert!(full.toolbar > STRIP_HEIGHT, "compact {compact}");
        let lift = scroll_edge::toolbar_edge_lift(full.header, full.card.y, full.toolbar);
        assert!(
            lift > 0.0,
            "compact {compact}: the list lifts to its toolbar line"
        );
        let sidebar = browser.drawn(cx, "sidebar");
        let list = scroll_the_list(&browser, cx);
        let lifted_top = points(sidebar.top()) + full.first_row_top - lift;
        assert!(
            (points(list.top()) - lifted_top).abs() < 0.5,
            "compact {compact}: the scrolled list clips at {:?}, not at the toolbar line {lifted_top}",
            list.top()
        );

        browser.host.scroll_toolbar_down(&browser.active());
        browser.redraw(cx);
        crate::sidebar::motion_clock::advance(GLIDE);
        settle(&browser, cx);
        let collapsed = layout(&browser, cx);
        assert_eq!(collapsed.toolbar, STRIP_HEIGHT, "compact {compact}");
        let still = browser.drawn(cx, "sidebar-list");
        assert!(
            (points(still.top()) - lifted_top).abs() < 0.5,
            "compact {compact}: the collapsed toolbar moved the list clip from {lifted_top} to {:?}",
            still.top()
        );
        assert!(
            points(still.top()) >= points(sidebar.top()) + collapsed.header - lift - 0.5,
            "compact {compact}: the list clip rose into the header"
        );
    }
}

#[gpui::test]
fn vertical_sidebar_stays_aligned_when_bookmarks_or_share_bar_toggles(cx: &mut TestAppContext) {
    let _clock = SteppedClock::start();
    for (compact, appearance) in [(false, "light"), (true, "dark")] {
        let browser = open_with_overflowing_tabs(cx);
        let web_tab = browser.active();
        set(
            &browser,
            cx,
            SettingsPatch::new()
                .set("bookmarksBar", "newTab")
                .set("compactToolbar", compact)
                .set("appearance", appearance)
                .set("showClearButton", true),
        );
        settle(&browser, cx);

        let web_layout = layout(&browser, cx);
        assert_eq!(web_layout.layout, state::model::EffectiveLayout::Sidebar);
        assert!(web_layout.toolbar_row > 0.0);
        assert_eq!(web_layout.toolbar, web_layout.toolbar_row);
        let web_divider = points(browser.drawn(cx, "clear-divider").top());

        let ntp_tab = browser
            .host
            .store()
            .dispatch(Action::NewTab {
                window: browser.window.clone(),
                tab: state::NewTab::default(),
            })
            .expect("new tab")
            .tab
            .expect("new tab id");
        settle(&browser, cx);

        let ntp_layout = layout(&browser, cx);
        assert!(ntp_layout.toolbar > ntp_layout.toolbar_row);
        assert_eq!(ntp_layout.toolbar_row, web_layout.toolbar_row);
        let ntp_divider = points(browser.drawn(cx, "clear-divider").top());
        assert!(
            (ntp_divider - web_divider).abs() < 0.5,
            "compact={compact} {appearance}: divider jumped from {web_divider} to {ntp_divider}"
        );

        browser.activate_tab(cx, &web_tab);
        settle(&browser, cx);
        let back_divider = points(browser.drawn(cx, "clear-divider").top());
        assert!(
            (back_divider - web_divider).abs() < 0.5,
            "compact={compact} {appearance}: divider shifted returning to web tab ({web_divider} -> {back_divider})"
        );

        browser.host.set_share_bar(
            &web_tab,
            &ntp_tab,
            crate::media::share::TabShare {
                id: 1,
                switchable: true,
                captured: web_tab.clone(),
                origin: "https://meet.example".into(),
                dismissed: Default::default(),
            },
        );
        settle(&browser, cx);
        let share_layout = layout(&browser, cx);
        assert!(share_layout.toolbar > share_layout.toolbar_row);
        let share_divider = points(browser.drawn(cx, "clear-divider").top());
        assert!(
            (share_divider - web_divider).abs() < 0.5,
            "compact={compact} {appearance}: share bar shifted divider ({web_divider} -> {share_divider})"
        );
        browser.host.clear_share_bar(&web_tab);
        settle(&browser, cx);

        let web_list = points(scroll_the_list(&browser, cx).top());
        browser.activate_tab(cx, &ntp_tab);
        settle(&browser, cx);
        let ntp_list = points(browser.drawn(cx, "sidebar-list").top());
        assert!(
            (ntp_list - web_list).abs() < 0.5,
            "compact={compact} {appearance}: scrolled list clip jumped from {web_list} to {ntp_list}"
        );

        browser.activate_tab(cx, &web_tab);
        browser.host.set_share_bar(
            &web_tab,
            &ntp_tab,
            crate::media::share::TabShare {
                id: 2,
                switchable: true,
                captured: web_tab.clone(),
                origin: "https://meet.example".into(),
                dismissed: Default::default(),
            },
        );
        settle(&browser, cx);
        let share_list = points(browser.drawn(cx, "sidebar-list").top());
        assert!(
            (share_list - web_list).abs() < 0.5,
            "compact={compact} {appearance}: share bar shifted scrolled list clip ({web_list} -> {share_list})"
        );
        browser.host.clear_share_bar(&web_tab);
        settle(&browser, cx);

        let row = theme::layout::toolbar::row(compact).height;
        set(
            &browser,
            cx,
            SettingsPatch::new()
                .set("minimalismMode", true)
                .set("bookmarksBar", "never"),
        );
        settle(&browser, cx);
        let bare = layout(&browser, cx);
        assert_eq!(bare.toolbar_row, 0.0);
        assert_eq!(scroll_edge::list_edge_lift(&bare, row), 0.0);
        let bare_list = points(browser.drawn(cx, "sidebar-list").top());

        set(
            &browser,
            cx,
            SettingsPatch::new().set("bookmarksBar", "always"),
        );
        settle(&browser, cx);
        let bare_with_bar = layout(&browser, cx);
        assert_eq!(bare_with_bar.toolbar_row, 0.0);
        assert!(bare_with_bar.toolbar > 0.0);
        assert_eq!(scroll_edge::list_edge_lift(&bare_with_bar, row), 0.0);
        let bare_bar_list = points(browser.drawn(cx, "sidebar-list").top());
        assert!(
            (bare_bar_list - bare_list).abs() < 0.5,
            "compact={compact} {appearance}: toolbarless sidebar shifted with bookmarks bar ({bare_list} -> {bare_bar_list})"
        );

        set(
            &browser,
            cx,
            SettingsPatch::new()
                .set("minimalismMode", false)
                .set("tabLayout", "top")
                .set("bookmarksBar", "newTab"),
        );
        settle(&browser, cx);
        let top_web = layout(&browser, cx);
        assert_eq!(top_web.layout, state::model::EffectiveLayout::TopStrip);
        assert_eq!(scroll_edge::list_edge_lift(&top_web, row), 0.0);
        browser.activate_tab(cx, &ntp_tab);
        settle(&browser, cx);
        let top_ntp = layout(&browser, cx);
        assert_eq!(top_ntp.layout, state::model::EffectiveLayout::TopStrip);
        assert!(top_ntp.toolbar > top_ntp.toolbar_row);
        assert_eq!(scroll_edge::list_edge_lift(&top_ntp, row), 0.0);
    }
}
