use gpui::{AppContext as _, Bounds, Pixels, TestAppContext, VisualTestContext, px, size};
use state::Action;
use state::settings::SettingsPatch;
use state::windows::WindowKind;

use super::support::{Browser, FRAME, SteppedClock};
use super::usage_sharing::sharing_on;
use crate::UiHost as _;
use crate::window::layout::Rect;

const NARROW: (f32, f32) = (754.0, 856.0);
const WIDE: (f32, f32) = (1512.0, 949.0);
const MOVES: &str = "sidebar_empty_window_new_tab_moves";

fn resize(browser: &Browser, cx: &mut TestAppContext, (width, height): (f32, f32)) {
    VisualTestContext::from_window(browser.handle.into(), cx)
        .simulate_resize(size(px(width), px(height)));
}

fn new_tab_window(cx: &mut TestAppContext, window: (f32, f32), side: &str) -> Browser {
    new_tab_window_with(cx, window, side, |settings| settings)
}

fn new_tab_window_with(
    cx: &mut TestAppContext,
    window: (f32, f32),
    side: &str,
    more: impl FnOnce(SettingsPatch) -> SettingsPatch,
) -> Browser {
    new_tab_window_of(cx, WindowKind::Main, window, side, more)
}

fn new_tab_window_of(
    cx: &mut TestAppContext,
    kind: WindowKind,
    window: (f32, f32),
    side: &str,
    more: impl FnOnce(SettingsPatch) -> SettingsPatch,
) -> Browser {
    let settings = more(
        SettingsPatch::new()
            .set("addressBar", "sidebar")
            .set("autoHideTabs", true)
            .set("sidebarSide", side),
    );
    let browser = Browser::open_seeded(
        cx,
        kind,
        |host| {
            host.dispatch(Action::UpdateSettings {
                patch: settings,
                from_sync: false,
            });
        },
        None,
        |_| {},
    );
    resize(&browser, cx, window);
    browser
}

fn frame(browser: &Browser, cx: &mut TestAppContext) {
    crate::sidebar::motion_clock::advance(FRAME);
    cx.executor().advance_clock(FRAME);
    cx.run_until_parked();
    browser.redraw(cx);
}

fn settle(browser: &Browser, cx: &mut TestAppContext) {
    for _ in 0..40 {
        frame(browser, cx);
    }
}

fn peek(browser: &Browser, cx: &mut TestAppContext) -> Option<Rect> {
    browser.view(cx, |view| view.chrome_layout().and_then(|l| l.peek))
}

fn left(bounds: Bounds<Pixels>) -> f32 {
    f32::from(bounds.origin.x)
}

fn right(bounds: Bounds<Pixels>) -> f32 {
    f32::from(bounds.origin.x + bounds.size.width)
}

fn centre(bounds: Bounds<Pixels>) -> f32 {
    f32::from(bounds.origin.x + bounds.size.width / 2.0)
}

fn bar_and_mark(browser: &Browser, cx: &mut TestAppContext) -> (Bounds<Pixels>, Bounds<Pixels>) {
    (
        browser.bounds(cx, "ntp-bar").expect("the New Tab bar"),
        browser.bounds(cx, "ntp-mark").expect("the Ardia mark"),
    )
}

fn assert_clear_of(peek: Rect, item: Bounds<Pixels>, trailing: bool, what: &str) {
    if trailing {
        assert!(
            right(item) <= peek.x + 0.5,
            "the {what} ends at {} under a sidebar that starts at {}",
            right(item),
            peek.x
        );
    } else {
        assert!(
            left(item) >= peek.right() - 0.5,
            "the {what} starts at {} under a sidebar that ends at {}",
            left(item),
            peek.right()
        );
    }
}

fn floats_out_over_a_narrow_new_tab_window(cx: &mut TestAppContext, trailing: bool) {
    floats_out_over_a_narrow_new_tab_window_with(
        cx,
        trailing,
        if trailing {
            "ntp-beside-right-peek"
        } else {
            "ntp-beside-left-peek"
        },
        |settings| settings,
    );
}

fn floats_out_over_a_narrow_new_tab_window_with(
    cx: &mut TestAppContext,
    trailing: bool,
    tag: &str,
    more: impl FnOnce(SettingsPatch) -> SettingsPatch,
) {
    let _clock = SteppedClock::start();
    let sharing = sharing_on(tag);
    let browser = new_tab_window_with(cx, NARROW, if trailing { "right" } else { "left" }, more);
    let mut sampled = 0;
    for _ in 0..40 {
        frame(&browser, cx);
        let Some(peek) = peek(&browser, cx) else {
            continue;
        };
        let (bar, mark) = bar_and_mark(&browser, cx);
        assert_clear_of(peek, bar, trailing, "bar");
        assert_clear_of(peek, mark, trailing, "mark");
        sampled += 1;
    }
    assert!(
        sampled > 0,
        "the empty window never floated the sidebar out"
    );
    let peek = peek(&browser, cx).expect("the empty window holds the sidebar out");
    assert_eq!(
        browser.view(cx, |view| view.chrome_layout().map(|l| l.peek_shown())),
        Some(1.0)
    );
    let page = browser
        .bounds(cx, "new-tab-page")
        .expect("the New Tab page");
    let (bar, mark) = bar_and_mark(&browser, cx);
    assert_clear_of(peek, bar, trailing, "bar");
    assert_clear_of(peek, mark, trailing, "mark");
    assert!(
        left(bar) >= left(page) && right(bar) <= right(page),
        "the bar spills out of the page: {bar:?} in {page:?}"
    );
    assert!(
        (centre(mark) - centre(bar)).abs() <= 0.5,
        "the mark {} isn't over the bar {}",
        centre(mark),
        centre(bar)
    );
    assert_eq!(sharing.take_one(MOVES), 1);
    browser.keys(cx, "cmd-l");
    settle(&browser, cx);
    let panel = browser
        .bounds(cx, "command-panel")
        .expect("the focused New Tab bar");
    assert_clear_of(peek, panel, trailing, "focused bar");
}

#[gpui::test]
fn the_new_tab_bar_and_mark_make_room_for_a_sidebar_floating_out_over_an_empty_window(
    cx: &mut TestAppContext,
) {
    floats_out_over_a_narrow_new_tab_window(cx, false);
}

#[gpui::test]
fn the_new_tab_bar_and_mark_make_room_for_a_right_sidebar_floating_out_over_an_empty_window(
    cx: &mut TestAppContext,
) {
    floats_out_over_a_narrow_new_tab_window(cx, true);
}

#[gpui::test]
fn a_wide_empty_window_keeps_the_new_tab_bar_centred(cx: &mut TestAppContext) {
    let _clock = SteppedClock::start();
    let sharing = sharing_on("ntp-beside-wide-peek");
    let browser = new_tab_window(cx, WIDE, "left");
    settle(&browser, cx);
    assert!(
        peek(&browser, cx).is_some(),
        "the empty window holds the sidebar out"
    );
    let page = browser
        .bounds(cx, "new-tab-page")
        .expect("the New Tab page");
    let (bar, mark) = bar_and_mark(&browser, cx);
    assert!(
        (centre(bar) - centre(page) - 1.0).abs() <= 0.5,
        "the bar moved off centre in a wide window: {} in a page centred on {}",
        centre(bar),
        centre(page)
    );
    assert_eq!(f32::from(bar.size.width), 652.0);
    assert!((centre(mark) - centre(bar)).abs() <= 0.5);
    assert_eq!(sharing.take_one(MOVES), 0);
}

#[gpui::test]
fn a_hover_peek_over_a_new_tab_in_a_busy_window_leaves_the_bar_where_it_was(
    cx: &mut TestAppContext,
) {
    let _clock = SteppedClock::start();
    let sharing = sharing_on("ntp-beside-hover-peek");
    let browser = Browser::open(cx);
    resize(&browser, cx, NARROW);
    browser.act(
        cx,
        Action::UpdateSettings {
            patch: SettingsPatch::new().set("addressBar", "sidebar"),
            from_sync: false,
        },
    );
    browser.keys(cx, "cmd-s");
    settle(&browser, cx);
    browser.keys(cx, "cmd-t");
    settle(&browser, cx);
    assert_eq!(browser.tab_count(), 2);
    assert!(
        peek(&browser, cx).is_none(),
        "a busy window floated the sidebar out"
    );
    let (before, _) = bar_and_mark(&browser, cx);
    browser
        .handle
        .update(cx, |view, window, cx| {
            view.handle(crate::msg::Msg::EdgeHover(false), window, cx);
            view.handle(crate::msg::Msg::EdgeHover(true), window, cx);
        })
        .expect("open");
    settle(&browser, cx);
    assert!(
        peek(&browser, cx).is_some(),
        "the hover did not float the sidebar out"
    );
    let (after, _) = bar_and_mark(&browser, cx);
    assert_eq!(left(after), left(before));
    assert_eq!(after.size.width, before.size.width);
    assert_eq!(sharing.take_one(MOVES), 0);
}

#[gpui::test]
fn the_new_tab_bar_makes_room_for_a_sidebar_floating_out_over_a_frameless_page(
    cx: &mut TestAppContext,
) {
    floats_out_over_a_narrow_new_tab_window_with(cx, false, "ntp-beside-frameless-peek", |s| {
        s.set("pageFrame", 0)
    });
}

#[gpui::test]
fn the_new_tab_bar_makes_room_for_a_right_sidebar_floating_out_over_a_frameless_page(
    cx: &mut TestAppContext,
) {
    floats_out_over_a_narrow_new_tab_window_with(
        cx,
        true,
        "ntp-beside-frameless-right-peek",
        |s| s.set("pageFrame", 0),
    );
}

#[gpui::test]
fn the_move_is_counted_when_a_dock_narrows_the_page_under_the_bar(cx: &mut TestAppContext) {
    const DOCKED: (f32, f32) = (1300.0, 900.0);
    let _clock = SteppedClock::start();
    let sharing = sharing_on("ntp-beside-dock-peek");
    let browser = new_tab_window(cx, DOCKED, "left");
    settle(&browser, cx);
    let (centred, _) = bar_and_mark(&browser, cx);
    assert_eq!(f32::from(centred.size.width), 652.0);
    let undocked = browser
        .bounds(cx, "new-tab-page")
        .expect("the New Tab page");
    assert_eq!(
        sharing.take_one(MOVES),
        0,
        "the bar sits clear of the sidebar before the dock opens"
    );
    let dock = cx.update(|cx| {
        crate::chrome_slots::register_dock_panel(
            state::docks::DockEdge::Right,
            crate::chrome_slots::DockPanel {
                id: "files".into(),
                title: "Files".into(),
                owner: "p".into(),
                view: cx.new(|_| gpui::EmptyView).into(),
            },
            cx,
        )
    });
    settle(&browser, cx);
    let peek = peek(&browser, cx).expect("the empty window holds the sidebar out");
    let page = browser
        .bounds(cx, "new-tab-page")
        .expect("the New Tab page");
    let (bar, mark) = bar_and_mark(&browser, cx);
    assert!(
        right(page) + 100.0 < right(undocked),
        "the dock never narrowed the page, so this checks nothing: {page:?}"
    );
    assert!(
        centre(bar) > centre(page) + 2.0,
        "the bar stayed centred in the narrowed page, so this checks nothing: {bar:?} in {page:?}"
    );
    assert_clear_of(peek, bar, false, "bar");
    assert_clear_of(peek, mark, false, "mark");
    assert_eq!(sharing.take_one(MOVES), 1);
    cx.update(|cx| dock.dispose(cx));
}

#[gpui::test]
fn an_empty_card_under_the_command_bar_counts_no_new_tab_move(cx: &mut TestAppContext) {
    let _clock = SteppedClock::start();
    let sharing = sharing_on("ntp-beside-command-bar-peek");
    let browser = new_tab_window_with(cx, NARROW, "left", |s| s.set("newTabOpens", "commandBar"));
    settle(&browser, cx);
    assert!(
        peek(&browser, cx).is_some(),
        "the empty window holds the sidebar out"
    );
    assert!(
        browser.bounds(cx, "ntp-bar").is_none(),
        "the Command Bar setting draws no New Tab bar"
    );
    assert_eq!(sharing.take_one(MOVES), 0);
}

fn assert_bar_clear_while_the_sidebar_leaves(
    browser: &Browser,
    cx: &mut TestAppContext,
    drawn: &'static str,
) -> usize {
    let mut sampled = 0;
    for _ in 0..40 {
        frame(browser, cx);
        let (Some(peek), Some(_)) = (peek(browser, cx), browser.bounds(cx, drawn)) else {
            continue;
        };
        let (bar, mark) = bar_and_mark(browser, cx);
        assert_clear_of(peek, bar, false, "bar");
        assert_clear_of(peek, mark, false, "mark");
        sampled += 1;
    }
    sampled
}

#[gpui::test]
fn the_bar_stays_clear_while_the_sidebar_slides_away_from_a_window_no_longer_empty(
    cx: &mut TestAppContext,
) {
    let _clock = SteppedClock::start();
    let browser = new_tab_window(cx, NARROW, "left");
    settle(&browser, cx);
    assert!(peek(&browser, cx).is_some());
    browser
        .host
        .store()
        .dispatch(Action::NewTab {
            window: browser.window.clone(),
            tab: state::NewTab {
                url: Some("https://example.com/next".into()),
                background: true,
                ..state::NewTab::default()
            },
        })
        .expect("a background tab");
    let sampled = assert_bar_clear_while_the_sidebar_leaves(&browser, cx, "new-tab-page");
    assert!(
        sampled > 0,
        "the sidebar went away in one frame, so this checks nothing"
    );
    assert!(
        peek(&browser, cx).is_none(),
        "the sidebar stayed out over a window that is no longer empty"
    );
}

#[gpui::test]
fn the_lingering_new_tab_keeps_its_bar_clear_of_the_sidebar_sliding_away(cx: &mut TestAppContext) {
    let _clock = SteppedClock::start();
    let browser = new_tab_window(cx, NARROW, "left");
    settle(&browser, cx);
    assert!(peek(&browser, cx).is_some());
    let opened = browser
        .host
        .store()
        .dispatch(Action::NewTab {
            window: browser.window.clone(),
            tab: state::NewTab {
                url: Some("https://example.com/next".into()),
                ..state::NewTab::default()
            },
        })
        .expect("a new tab")
        .tab
        .expect("a tab id");
    browser.host.set_native_views(
        opened,
        Some(engine::NativeViewHandle(
            std::ptr::NonNull::<u8>::dangling().as_ptr().cast(),
        )),
        None,
    );
    let sampled = assert_bar_clear_while_the_sidebar_leaves(&browser, cx, "new-tab-linger");
    assert!(
        sampled > 0,
        "the New Tab page never lingered under the leaving sidebar, so this checks nothing"
    );
}

fn incognito_makes_room_for_a_floating_sidebar(cx: &mut TestAppContext, trailing: bool) {
    let _clock = SteppedClock::start();
    let side = if trailing { "right" } else { "left" };
    let browser = new_tab_window_of(cx, WindowKind::Incognito, NARROW, side, |s| s);
    settle(&browser, cx);
    let peek = peek(&browser, cx).expect("the empty window holds the sidebar out");
    let page = browser
        .bounds(cx, "new-tab-page")
        .expect("the New Tab page");
    let bar = browser.bounds(cx, "ntp-bar").expect("the Incognito box");
    let eyes = browser
        .bounds(cx, "ntp-incognito-eyes")
        .expect("the Incognito eyes");
    assert_clear_of(peek, bar, trailing, "box");
    assert_clear_of(peek, eyes, trailing, "eyes");
    assert!(
        left(bar) >= left(page) && right(bar) <= right(page),
        "the box spills out of the page: {bar:?} in {page:?}"
    );
    assert!((centre(eyes) - centre(bar)).abs() <= 0.5);
}

#[gpui::test]
fn the_incognito_box_and_eyes_make_room_for_a_floating_sidebar(cx: &mut TestAppContext) {
    incognito_makes_room_for_a_floating_sidebar(cx, false);
}

#[gpui::test]
fn the_incognito_box_and_eyes_make_room_for_a_floating_right_sidebar(cx: &mut TestAppContext) {
    incognito_makes_room_for_a_floating_sidebar(cx, true);
}
