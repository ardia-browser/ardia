use gpui::{TestAppContext, point, px};

use super::sidebar_edge_counts::{counted, edge_counts, move_to};
use super::sidebar_peek_holds::hide_sidebar;
use super::support::{Browser, peeking};
use super::usage_sharing::sharing_on;

#[gpui::test]
fn a_hover_a_page_holding_the_pointer_refused_is_counted(cx: &mut TestAppContext) {
    let sharing = sharing_on("edge-counts-held");
    let browser = Browser::open(cx);
    let page = browser.drawn(cx, "page").center();
    hide_sidebar(&browser, cx);
    browser.host.hold_pointer(browser.active());
    move_to(&browser, cx, page);
    move_to(&browser, cx, point(px(1.), page.y));
    assert!(!peeking(&browser));
    assert_eq!(
        edge_counts(&sharing),
        counted(&[
            "heard_before_command_bar",
            "page_held_before_command_bar",
            "reached_before_command_bar",
        ])
    );
}
