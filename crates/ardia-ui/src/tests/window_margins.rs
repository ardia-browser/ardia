use ardia_state::Action;
use ardia_state::settings::SettingsPatch;
use gpui::{Modifiers, TestAppContext, VisualTestContext, point, px};

use super::support::Browser;
use super::usage_sharing::sharing_on;

fn framed_with_hidden_sidebar(cx: &mut TestAppContext) -> Browser {
    cx.update(|cx| cx.set_reduce_motion(true));
    let browser = Browser::open(cx);
    browser.act(
        cx,
        Action::UpdateSettings {
            patch: SettingsPatch::new()
                .set("addressBar", "sidebar")
                .set("autoHideTabs", true)
                .set("pageFrame", 9.0),
            from_sync: false,
        },
    );
    browser.redraw(cx);
    browser
}

fn click(browser: &Browser, cx: &mut TestAppContext, x: f32, y: f32) {
    let mut visual = VisualTestContext::from_window(browser.handle.into(), cx);
    visual.simulate_click(point(px(x), px(y)), Modifiers::none());
    visual.run_until_parked();
}

fn moves(browser: &Browser, cx: &TestAppContext) -> usize {
    cx.window_moves_started(browser.handle.into())
}

#[gpui::test]
fn a_press_on_the_page_frame_above_the_card_moves_the_window(cx: &mut TestAppContext) {
    let sharing = sharing_on("window-margin-drags");
    let browser = framed_with_hidden_sidebar(cx);
    let layout = browser.view(cx, |view| view.layout).expect("laid out");
    assert_eq!(layout.sidebar, None, "{layout:?}");
    assert_eq!(layout.card.y, 9.0, "{layout:?}");
    click(&browser, cx, layout.width / 2.0, 4.0);
    assert_eq!(moves(&browser, cx), 1);
    let taken = sharing.taken();
    assert_eq!(
        super::usage_sharing::Sharing::count_of(&taken, "window_margin_drags"),
        1
    );
    assert_eq!(
        super::usage_sharing::Sharing::count_of(&taken, "window_drags_native"),
        1
    );
    for (x, y) in [
        (4.0, layout.height / 2.0),
        (layout.width - 4.0, layout.height / 2.0),
        (layout.width / 2.0, layout.height - 4.0),
    ] {
        click(&browser, cx, x, y);
    }
    assert_eq!(moves(&browser, cx), 4);
}

#[gpui::test]
fn a_press_inside_the_card_does_not_move_the_window(cx: &mut TestAppContext) {
    let browser = framed_with_hidden_sidebar(cx);
    let layout = browser.view(cx, |view| view.layout).expect("laid out");
    let card = layout.card;
    click(&browser, cx, card.x + card.w / 2.0, card.y + card.h / 2.0);
    click(&browser, cx, card.x + card.w / 2.0, card.y + 2.0);
    assert_eq!(moves(&browser, cx), 0);
}

fn row_selector(tab: &ardia_state::TabId) -> &'static str {
    Box::leak(format!("tab-row:{}", tab.as_str()).into_boxed_str())
}

#[gpui::test]
fn sidebar_controls_keep_their_presses_and_each_drag_area_moves_the_window_once(
    cx: &mut TestAppContext,
) {
    cx.update(|cx| cx.set_reduce_motion(true));
    let browser = Browser::open(cx);
    browser.act(
        cx,
        Action::UpdateSettings {
            patch: SettingsPatch::new()
                .set("addressBar", "sidebar")
                .set("autoHideTabs", false)
                .set("pageFrame", 9.0),
            from_sync: false,
        },
    );
    browser.redraw(cx);
    let layout = browser.view(cx, |view| view.layout).expect("laid out");
    assert!(layout.sidebar.is_some(), "{layout:?}");
    let row = browser
        .bounds(cx, row_selector(&browser.active()))
        .expect("the tab row");
    let handle = browser.bounds(cx, "sidebar-resize").expect("the handle");
    let empty = browser.bounds(cx, "sidebar-empty").expect("empty sidebar");
    for at in [row.center(), handle.center()] {
        click(&browser, cx, f32::from(at.x), f32::from(at.y));
    }
    assert_eq!(moves(&browser, cx), 0);
    let at = empty.center();
    click(&browser, cx, f32::from(at.x), f32::from(at.y));
    assert_eq!(moves(&browser, cx), 1);
    click(
        &browser,
        cx,
        layout.card.x + layout.card.w / 2.0,
        layout.card.y / 2.0,
    );
    assert_eq!(moves(&browser, cx), 2);
}
