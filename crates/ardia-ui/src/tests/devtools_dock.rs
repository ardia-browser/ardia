use ardia_state::Action;
use ardia_state::model::Orientation;
use gpui::{AppContext as _, Bounds, Pixels, TestAppContext, point, px, size};

use super::support::Browser;

fn handle_of(raw: usize) -> ardia_engine::NativeViewHandle {
    ardia_engine::NativeViewHandle(raw as *mut std::ffi::c_void)
}

fn painted(browser: &Browser, cx: &mut TestAppContext) -> Vec<Bounds<Pixels>> {
    cx.update_window(browser.handle.into(), |_, window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
        let scale = window.scale_factor();
        window
            .rendered_scene()
            .attached_native_views()
            .map(|view| {
                Bounds::new(
                    point(
                        px(view.bounds.origin.x.0 / scale),
                        px(view.bounds.origin.y.0 / scale),
                    ),
                    size(
                        px(view.bounds.size.width.0 / scale),
                        px(view.bounds.size.height.0 / scale),
                    ),
                )
            })
            .collect()
    })
    .expect("open")
}

#[gpui::test]
fn docked_devtools_fill_the_slot_and_the_page_sits_where_devtools_put_it(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    let tab = browser.new_tab(cx, "https://docked.example/");
    browser.host.set_native_views(
        tab.clone(),
        Some(handle_of(0x4200_0100)),
        Some(handle_of(0x4200_0200)),
    );
    browser
        .host
        .set_devtools_page(tab, ardia_engine::Rect::new(0.0, 0.0, 300.0, 200.0));
    browser.redraw(cx);

    let slot = browser.bounds(cx, "page").expect("the page slot");
    assert_eq!(
        painted(&browser, cx),
        [slot, Bounds::new(slot.origin, size(px(300.), px(200.))),],
        "DevTools cover the whole slot and the page is drawn over them at the rect DevTools left for it"
    );
}

#[gpui::test]
fn devtools_in_a_lower_split_pane_lay_out_for_the_area_below_its_toolbar(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    let upper = browser.new_tab(cx, "https://upper.example/");
    let lower = browser.new_tab(cx, "https://lower.example/");
    browser
        .host
        .set_native_views(upper.clone(), Some(handle_of(0x4300_0100)), None);
    browser.host.set_native_views(
        lower.clone(),
        Some(handle_of(0x4300_0200)),
        Some(handle_of(0x4300_0300)),
    );
    browser.act(
        cx,
        Action::SplitTabs {
            tabs: vec![upper, lower.clone()],
            orientation: Orientation::Vertical,
        },
    );
    browser.redraw(cx);

    let [_, covered, _] = painted(&browser, cx)[..] else {
        panic!("the upper page, then the lower pane's DevTools and page are drawn");
    };
    let asked = browser
        .host
        .devtools_slot(&lower)
        .expect("the lower pane asked DevTools where its page goes");
    assert_eq!(
        (asked.width as f32, asked.height as f32),
        (
            f32::from(covered.size.width),
            f32::from(covered.size.height)
        ),
        "DevTools lay out for the area they cover, below the pane's own toolbar"
    );
}
