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
