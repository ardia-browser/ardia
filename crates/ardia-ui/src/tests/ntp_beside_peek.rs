use std::time::Duration;

use ardia_state::Action;
use ardia_state::settings::SettingsPatch;
use gpui::{Bounds, Pixels, TestAppContext, VisualTestContext, px, size};

use super::support::Browser;
use crate::UiHost as _;
use crate::window::layout::Rect;

const FRAME: Duration = Duration::from_micros(16_667);
const NARROW: (f32, f32) = (754.0, 856.0);
const WIDE: (f32, f32) = (1512.0, 949.0);
const MOVES: &str = "sidebar_empty_window_new_tab_moves";

struct Sharing {
    dir: std::path::PathBuf,
    on: Option<ardia_telemetry::consent::Consent>,
    _scope: ardia_telemetry::scope::Entered,
}

impl Drop for Sharing {
    fn drop(&mut self) {
        ardia_telemetry::client::stop();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn sharing_on(tag: &str) -> Sharing {
    let scope = ardia_telemetry::scope::isolated();
    let dir = std::env::temp_dir().join(format!("ardia-ui-{tag}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("dir");
    std::fs::write(
        dir.join("telemetry.json"),
        serde_json::json!({"version": 2, "sharing": true, "installId": "11111111-2222-4333-8444-555555555559", "decidedAt": 1, "askDoneAt": 1, "epoch": tag}).to_string(),
    )
    .expect("doc");
    let _ = ardia_telemetry::client::start(ardia_telemetry::Config {
        data_dir: dir.clone(),
        info: ardia_telemetry::AppInfo {
            isolated: true,
            ..ardia_telemetry::AppInfo::default()
        },
        url: None,
        poster: None,
        continuing: true,
        launch_props: serde_json::Map::new(),
    });
    let on = ardia_telemetry::consent_now();
    assert!(on.is_some(), "sharing is on for this test");
    Sharing {
        dir,
        on,
        _scope: scope,
    }
}

fn taken(sharing: &Sharing, field: &str) -> u64 {
    ardia_telemetry::counts::take(sharing.on.as_ref())
        .get(field)
        .and_then(serde_json::Value::as_u64)
        .unwrap_or(0)
}

fn resize(browser: &Browser, cx: &mut TestAppContext, (width, height): (f32, f32)) {
    VisualTestContext::from_window(browser.handle.into(), cx)
        .simulate_resize(size(px(width), px(height)));
}

fn new_tab_window(cx: &mut TestAppContext, window: (f32, f32), side: &str) -> Browser {
    let settings = SettingsPatch::new()
        .set("addressBar", "sidebar")
        .set("autoHideTabs", true)
        .set("sidebarSide", side);
    let browser = Browser::open_seeded(
        cx,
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
    std::thread::sleep(FRAME);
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
    let sharing = sharing_on(if trailing {
        "ntp-beside-right-peek"
    } else {
        "ntp-beside-left-peek"
    });
    let browser = new_tab_window(cx, NARROW, if trailing { "right" } else { "left" });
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
    assert_eq!(taken(&sharing, MOVES), 1);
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
    assert_eq!(taken(&sharing, MOVES), 0);
}

#[gpui::test]
fn a_hover_peek_over_a_new_tab_in_a_busy_window_leaves_the_bar_where_it_was(
    cx: &mut TestAppContext,
) {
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
    assert_eq!(taken(&sharing, MOVES), 0);
}
