use gpui::{Hsla, Modifiers, TestAppContext};

use super::support::{Browser, setting, settle};

fn selected_icon_fill(browser: &Browser, cx: &mut TestAppContext) -> Option<Hsla> {
    let icon = browser.drawn(cx, "sidebar-rail-tab");
    let (quads, scale) = browser.update(cx, |_, window, _| {
        (window.painted_quads(), window.scale_factor())
    });
    let near = |painted: f32, laid: gpui::Pixels| (painted / scale - f32::from(laid)).abs() <= 1.0;
    quads
        .iter()
        .filter(|quad| {
            near(quad.bounds.origin.x.0, icon.origin.x)
                && near(quad.bounds.origin.y.0, icon.origin.y)
                && near(quad.bounds.size.width.0, icon.size.width)
                && near(quad.bounds.size.height.0, icon.size.height)
        })
        .filter_map(|quad| quad.background.as_solid())
        .find(|fill| fill.a > 0.001)
}

#[gpui::test]
fn the_selected_rail_icon_keeps_its_fill_under_the_pointer(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    setting(&browser, cx, "collapsedTabs", "icons");
    setting(&browser, cx, "autoHideTabs", true);
    settle(&browser, cx);
    let at_rest = selected_icon_fill(&browser, cx).expect("the selected icon has a fill");
    let icon = browser.drawn(cx, "sidebar-rail-tab");
    let mut pointer = browser.visual(cx);
    pointer.simulate_mouse_move(icon.center(), None, Modifiers::none());
    pointer.run_until_parked();
    browser.redraw(cx);
    assert_eq!(selected_icon_fill(&browser, cx), Some(at_rest));
}
