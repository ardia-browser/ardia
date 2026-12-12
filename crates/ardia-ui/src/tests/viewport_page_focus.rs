use std::time::Duration;

use ardia_state::{Action, TabId};
use gpui::{
    AppContext as _, Context, Entity, Focusable as _, IntoElement, ParentElement as _, Render,
    Styled as _, TestAppContext, Window, div, px,
};

use super::support::Browser;
use crate::chrome_slots::{self, Composition, Contribution, SlotId, view_contribution};
use crate::window::browser_window::{PAGE_FOCUS_RESTORE_WINDOW, PAGE_FOCUS_RETRY};
use crate::window::viewports::tab_viewport;

const FRAME: Duration = Duration::from_micros(16_667);

fn frames(browser: &Browser, cx: &mut TestAppContext, count: usize) {
    for _ in 0..count {
        std::thread::sleep(FRAME);
        cx.executor().advance_clock(FRAME);
        cx.update_window(browser.handle.into(), |_, window, cx| {
            window.simulate_next_frame(cx);
        })
        .expect("the window is open");
        cx.run_until_parked();
    }
}

fn retry_frames() -> usize {
    (PAGE_FOCUS_RETRY.as_micros() / FRAME.as_micros()) as usize + 3
}

fn page_holds_focus(browser: &Browser, cx: &mut TestAppContext, tab: &TabId) -> bool {
    browser
        .handle
        .update(cx, |view, window, cx| {
            view.natives
                .focus_handle(tab, cx)
                .is_some_and(|handle| handle.is_focused(window))
        })
        .expect("the window is open")
}

fn chrome_free_for_page(browser: &Browser, cx: &mut TestAppContext) -> bool {
    browser
        .handle
        .update(cx, |view, window, cx| view.chrome_free_for_page(window, cx))
        .expect("the window is open")
}

fn window_holds_focus(browser: &Browser, cx: &mut TestAppContext) -> bool {
    browser
        .handle
        .update(cx, |view, window, cx| {
            view.focus_handle(cx).is_focused(window)
        })
        .expect("the window is open")
}

fn two_pages(cx: &mut TestAppContext) -> (Browser, TabId, TabId) {
    let browser = Browser::open(cx);
    let first = browser.new_tab(cx, "https://viewport.test/first");
    let second = browser.new_tab(cx, "https://viewport.test/second");
    for (i, tab) in [&first, &second].into_iter().enumerate() {
        browser.host.set_native_views(
            tab.clone(),
            Some(ardia_engine::NativeViewHandle(
                (0x1000 * (i + 1)) as *mut std::ffi::c_void,
            )),
            None,
        );
    }
    browser.redraw(cx);
    browser.settle_rows(cx);
    std::thread::sleep(PAGE_FOCUS_RESTORE_WINDOW + Duration::from_millis(50));
    frames(&browser, cx, retry_frames());
    browser.act(cx, Action::ActivateTab { tab: first.clone() });
    frames(&browser, cx, retry_frames());
    assert!(
        page_holds_focus(&browser, cx, &first),
        "the active page has keyboard focus to begin with"
    );
    (browser, first, second)
}

struct Shown {
    tab: TabId,
    show: bool,
}

impl Render for Shown {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .absolute()
            .top_0()
            .right_0()
            .w(px(200.0))
            .h(px(200.0))
            .children(self.show.then(|| tab_viewport(self.tab.clone())))
    }
}

fn hide(shown: &Entity<Shown>, cx: &mut TestAppContext) {
    cx.update(|cx| {
        shown.update(cx, |shown, cx| {
            shown.show = false;
            cx.notify();
        })
    });
    cx.run_until_parked();
}

#[gpui::test]
fn unmounting_a_focused_background_viewport_returns_keyboard_focus_to_the_active_page(
    cx: &mut TestAppContext,
) {
    let (browser, first, second) = two_pages(cx);
    let shown = cx.update(|cx| {
        cx.new(|_| Shown {
            tab: second.clone(),
            show: true,
        })
    });
    let slot = cx.update(|cx| {
        chrome_slots::register(
            view_contribution(
                "side",
                SlotId::WindowRoot,
                Composition::Append,
                shown.clone().into(),
            ),
            cx,
        )
    });
    browser.redraw(cx);
    frames(&browser, cx, 2);
    browser
        .handle
        .update(cx, |view, window, cx| {
            assert!(
                view.natives.focus(&second, window, cx),
                "the background viewport's page takes keyboard focus"
            );
        })
        .expect("the window is open");
    cx.run_until_parked();
    assert!(page_holds_focus(&browser, cx, &second));
    assert_eq!(
        browser.active(),
        first,
        "focusing a viewport never activates its tab"
    );
    assert_eq!(
        browser
            .handle
            .read_with(cx, |view, _| view.focused_viewport())
            .expect("the window is open"),
        Some(second.clone())
    );

    hide(&shown, cx);
    frames(&browser, cx, retry_frames());
    assert!(
        browser
            .handle
            .read_with(cx, |view, _| view.focused_viewport().is_none())
            .expect("the window is open"),
        "unmounting clears the focused viewport"
    );
    assert!(
        chrome_free_for_page(&browser, cx),
        "the released page's focus handle no longer reads as chrome focus"
    );
    assert!(
        page_holds_focus(&browser, cx, &first),
        "the active page takes keyboard focus back when the focused viewport unmounts"
    );
    cx.update(|cx| assert!(slot.dispose(cx)));
}

#[gpui::test]
fn replacing_the_root_under_the_focused_page_hands_focus_to_the_next_page_shown(
    cx: &mut TestAppContext,
) {
    let (browser, first, second) = two_pages(cx);
    let shown = second.clone();
    let root = cx.update(|cx| {
        chrome_slots::register(
            Contribution::new(
                "tiles",
                SlotId::WindowRoot,
                Composition::Replace,
                move |_, _| {
                    div()
                        .size_full()
                        .child(tab_viewport(shown.clone()))
                        .into_any_element()
                },
            ),
            cx,
        )
    });
    browser.redraw(cx);
    frames(&browser, cx, 2);
    assert!(
        browser
            .handle
            .update(cx, |view, _, cx| view
                .natives
                .focus_handle(&first, cx)
                .is_none())
            .expect("the window is open"),
        "the replaced root released the focused page"
    );
    assert!(
        chrome_free_for_page(&browser, cx),
        "the released page's focus handle no longer reads as chrome focus"
    );
    assert!(
        window_holds_focus(&browser, cx),
        "keyboard focus stays on the browser window so its shortcuts keep working"
    );

    browser.act(
        cx,
        Action::ActivateTab {
            tab: second.clone(),
        },
    );
    frames(&browser, cx, retry_frames());
    assert!(
        page_holds_focus(&browser, cx, &second),
        "the page the replaced root shows takes keyboard focus once it is active"
    );
    cx.update(|cx| assert!(root.dispose(cx)));
}
