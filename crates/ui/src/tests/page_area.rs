use gpui::TestAppContext;
use state::model::Orientation;
use state::settings::SettingsPatch;
use state::shortcuts::Platform;
use state::{Action, PageUpdate};

use super::corner_plate_overlays::Drawn;
use super::support::{Browser, SteppedClock};

fn told(browser: &Browser) -> [f64; 2] {
    let (_, dips) = browser
        .host
        .measured_page_area()
        .expect("the window measured its page area");
    dips.map(f64::from)
}

fn page(browser: &Browser, cx: &mut TestAppContext) -> [f64; 2] {
    let page = browser.drawn(cx, "page").size;
    [page.width, page.height].map(|side| f64::from(f32::from(side)).round())
}

#[gpui::test]
fn a_new_tab_page_a_web_page_and_a_split_all_tell_the_whole_page_area(cx: &mut TestAppContext) {
    let _clock = SteppedClock::start();
    let browser = Browser::open_with(cx, |host| host.enable_page_slots());
    let web = browser.new_tab(cx, "https://area.test/");
    browser.redraw(cx);
    let whole = page(&browser, cx);
    assert_eq!(told(&browser), whole);
    assert_eq!(browser.host.measured_page_slots().len(), 1);

    let other = browser.new_tab(cx, "https://other.test/");
    browser.split_tabs(cx, vec![web, other], Orientation::Horizontal);
    browser.settle_split_motion(cx);
    browser.redraw(cx);
    assert_eq!(browser.host.measured_page_slots().len(), 2);
    assert_eq!(told(&browser), whole, "a pane's size is not the page area");

    browser.new_tab(cx, "");
    browser.redraw(cx);
    assert!(browser.host.measured_page_slots().is_empty());
    assert_eq!(
        told(&browser),
        whole,
        "a new tab page has no slot of its own"
    );
}

#[gpui::test]
fn a_bookmarks_bar_only_new_tabs_show_takes_nothing_from_the_other_tabs(cx: &mut TestAppContext) {
    let browser = Browser::open_with(cx, |host| host.enable_page_slots());
    browser.patch(cx, SettingsPatch::new().set("bookmarksBar", "newTab"));
    browser.new_tab(cx, "https://area.test/");
    browser.redraw(cx);
    let web = told(&browser);
    browser.new_tab(cx, "");
    browser.redraw(cx);
    assert!(page(&browser, cx)[1] < web[1], "the bar shows on a new tab");
    assert_eq!(told(&browser), web);
}

#[gpui::test]
fn a_split_that_hides_the_bookmarks_bar_leaves_its_room_out_of_the_other_tabs(
    cx: &mut TestAppContext,
) {
    let _clock = SteppedClock::start();
    let browser = Browser::open_with(cx, |host| host.enable_page_slots());
    browser.patch(cx, SettingsPatch::new().set("bookmarksBar", "always"));
    let left = browser.new_tab(cx, "https://left.test/");
    let right = browser.new_tab(cx, "https://right.test/");
    browser.redraw(cx);
    let whole = told(&browser);
    assert_eq!(page(&browser, cx), whole);
    browser.split_tabs(cx, vec![left, right], Orientation::Horizontal);
    browser.settle_split_motion(cx);
    browser.redraw(cx);
    let slot = browser.host.measured_page_slots()[0].1;
    assert!(slot.height > whole[1], "a split draws without the bar");
    assert_eq!(told(&browser), whole);
}

#[gpui::test]
fn a_split_in_a_narrow_window_leaves_the_row_of_window_buttons_to_the_other_tabs(
    cx: &mut TestAppContext,
) {
    let _drawn = Drawn::on(Platform::Linux, None);
    let _clock = SteppedClock::start();
    let browser = Browser::open_with(cx, |host| host.enable_page_slots());
    browser.patch(cx, SettingsPatch::new().set("windowButtons", "native"));
    let left = browser.new_tab(cx, "https://left.test/");
    let right = browser.new_tab(cx, "https://right.test/");
    let mut tried = Vec::new();
    for step in (12..46).rev() {
        let width = step as f32 * 20.0;
        gpui::VisualTestContext::from_window(browser.handle.into(), cx)
            .simulate_resize(gpui::size(gpui::px(width), gpui::px(700.0)));
        browser.redraw(cx);
        let layout = browser
            .view(cx, |view| view.layout)
            .expect("the window has a layout");
        tried.push((width, layout.card.w, layout.caption_row));
        if layout.caption_row > 0.0 {
            break;
        }
    }
    assert!(
        tried.last().is_some_and(|(_, _, row)| *row > 0.0),
        "no width gave the window buttons a row of their own: {tried:?}"
    );
    let whole = told(&browser);
    assert_eq!(page(&browser, cx), whole);
    browser.split_tabs(cx, vec![left, right], Orientation::Horizontal);
    browser.settle_split_motion(cx);
    browser.redraw(cx);
    assert_eq!(browser.host.measured_page_slots().len(), 2);
    let row = browser.view(cx, |view| view.layout.map(|layout| layout.caption_row));
    assert_eq!(row, Some(0.0), "the split has no such row");
    assert_eq!(told(&browser), whole, "a page alone still has that row");
}

#[gpui::test]
fn a_toolbar_the_scrolled_page_collapsed_is_still_left_out_of_the_other_tabs(
    cx: &mut TestAppContext,
) {
    let _clock = SteppedClock::start();
    let browser = Browser::open_with(cx, |host| host.enable_page_slots());
    browser.patch(
        cx,
        SettingsPatch::new().set("hideToolbarWhileScrolling", true),
    );
    let tab = browser.new_tab(cx, "https://long.test/");
    browser.redraw(cx);
    browser.redraw(cx);
    let whole = told(&browser);
    let full = page(&browser, cx);
    assert_eq!(full, whole);
    browser.host.scroll_toolbar_down(&tab);
    browser.redraw(cx);
    crate::sidebar::motion_clock::advance(std::time::Duration::from_secs(1));
    browser.redraw(cx);
    assert!(page(&browser, cx)[1] > full[1], "the toolbar collapsed");
    assert_eq!(told(&browser), whole);
}

#[gpui::test]
fn a_page_in_full_screen_keeps_the_area_the_other_tabs_come_back_to(cx: &mut TestAppContext) {
    let browser = Browser::open_with(cx, |host| host.enable_page_slots());
    let tab = browser.new_tab(cx, "https://video.test/");
    browser.redraw(cx);
    let before = told(&browser);
    browser.act(
        cx,
        Action::UpdatePage {
            tab,
            update: PageUpdate {
                fullscreen: Some(true),
                ..PageUpdate::default()
            },
        },
    );
    for _ in 0..3 {
        browser.redraw(cx);
        cx.executor()
            .advance_clock(crate::window::page_full_screen::DRAW_TIMEOUT);
    }
    browser.redraw(cx);
    let slot = browser.host.measured_page_slots()[0].1;
    assert!(slot.width > before[0], "the video fills the window");
    assert_eq!(told(&browser), before);
}
