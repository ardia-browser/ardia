use std::sync::Arc;

use ardia_state::Action;
use ardia_state::settings::SettingsPatch;
use ardia_state::windows::WindowKind;
use gpui::{
    AnyWindowHandle, Modifiers, MouseButton, Pixels, Point, TestAppContext, VisualTestContext,
    point, px,
};

use super::support::{Browser, CLICK_REACH};
use crate::little_ardia::LittleArdiaWindowView;
use crate::mock::MockUiHost;
use crate::{OpenWindowTarget, UiHost, open_little_ardia_window};

fn press(cx: &mut TestAppContext, handle: AnyWindowHandle, at: Point<Pixels>) {
    cx.executor().advance_clock(CLICK_REACH);
    let mut visual = VisualTestContext::from_window(handle, cx);
    visual.simulate_mouse_down(at, MouseButton::Left, Modifiers::none());
    visual.simulate_mouse_up(at, MouseButton::Left, Modifiers::none());
    visual.run_until_parked();
}

fn drag(cx: &mut TestAppContext, handle: AnyWindowHandle, from: Point<Pixels>, to: Point<Pixels>) {
    cx.executor().advance_clock(CLICK_REACH);
    let mut visual = VisualTestContext::from_window(handle, cx);
    visual.simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
    visual.simulate_mouse_move(to, MouseButton::Left, Modifiers::none());
    visual.run_until_parked();
}

fn toolbarless_browser(cx: &mut TestAppContext) -> Browser {
    let browser = Browser::open(cx);
    browser.act(
        cx,
        Action::UpdateSettings {
            patch: SettingsPatch::new()
                .set("addressBar", "sidebar")
                .set("pageFrame", 9),
            from_sync: false,
        },
    );
    browser.redraw(cx);
    browser
}

#[gpui::test]
fn the_frame_above_the_page_moves_a_window_with_no_toolbar(cx: &mut TestAppContext) {
    let browser = toolbarless_browser(cx);
    let handle: AnyWindowHandle = browser.handle.into();
    let (card, toolbar) = browser
        .view(cx, |view| {
            view.layout
                .as_ref()
                .map(|layout| (layout.card, layout.toolbar))
        })
        .expect("the window has a layout");
    assert!(card.y > 0.0, "the page sits inside a frame");
    assert_eq!(toolbar, 0.0, "no toolbar row to drag by");
    press(
        cx,
        handle,
        point(px(card.x + card.w / 2.0), px(card.y / 2.0)),
    );
    assert_eq!(cx.window_moves(handle), 1, "the top frame moves the window");
    press(
        cx,
        handle,
        point(px(card.right() + 2.0), px(card.y + card.h / 2.0)),
    );
    assert_eq!(
        cx.window_moves(handle),
        2,
        "so does the frame beside the page"
    );
}

#[gpui::test]
fn a_press_on_the_page_card_does_not_move_the_window(cx: &mut TestAppContext) {
    let browser = toolbarless_browser(cx);
    let handle: AnyWindowHandle = browser.handle.into();
    let card = browser
        .view(cx, |view| view.layout.as_ref().map(|layout| layout.card))
        .expect("the window has a layout");
    press(
        cx,
        handle,
        point(px(card.x + card.w / 2.0), px(card.y + card.h / 2.0)),
    );
    assert_eq!(cx.window_moves(handle), 0);
}

fn little_ardia(cx: &mut TestAppContext) -> AnyWindowHandle {
    cx.update(crate::bind_global_keybindings);
    let host = MockUiHost::fresh();
    let id = host
        .open_window(WindowKind::LittleArdia, Some("https://news.example/story"))
        .expect("a little window");
    let shared: Arc<dyn UiHost> = host;
    let handle = cx
        .update(|cx| {
            open_little_ardia_window(
                shared,
                OpenWindowTarget {
                    window_id: id,
                    ..OpenWindowTarget::default()
                },
                cx,
            )
        })
        .expect("little ardia opens")
        .downcast::<LittleArdiaWindowView>()
        .expect("a little ardia window");
    handle
        .update(cx, |_, window, _| window.activate_window())
        .expect("open");
    cx.run_until_parked();
    handle.into()
}

#[gpui::test]
fn dragging_little_ardias_address_moves_its_window(cx: &mut TestAppContext) {
    let handle = little_ardia(cx);
    let field = VisualTestContext::from_window(handle, cx)
        .debug_bounds("little-ardia-address")
        .expect("the address field is shown");
    let from = field.center();
    drag(cx, handle, from, point(from.x + px(1.0), from.y));
    assert_eq!(
        cx.window_moves(handle),
        0,
        "a press that barely moves stays a click"
    );
    let mut visual = VisualTestContext::from_window(handle, cx);
    visual.simulate_mouse_move(
        point(from.x + px(6.0), from.y + px(2.0)),
        MouseButton::Left,
        Modifiers::none(),
    );
    visual.run_until_parked();
    assert_eq!(
        cx.window_moves(handle),
        1,
        "a drag on the field moves the window"
    );
}

#[gpui::test]
fn little_ardias_side_and_bottom_frame_move_its_window(cx: &mut TestAppContext) {
    let handle = little_ardia(cx);
    let card = VisualTestContext::from_window(handle, cx)
        .debug_bounds("little-ardia-card")
        .expect("the page card is shown");
    press(cx, handle, point(card.origin.x - px(2.0), card.center().y));
    assert_eq!(
        cx.window_moves(handle),
        1,
        "the side frame moves the window"
    );
    press(cx, handle, point(card.center().x, card.bottom() + px(2.0)));
    assert_eq!(
        cx.window_moves(handle),
        2,
        "the bottom frame moves the window"
    );
    press(cx, handle, card.center());
    assert_eq!(cx.window_moves(handle), 2, "the page card doesn't");
}
