use gpui::{Bounds, Hsla, Modifiers, MouseButton, Pixels, TestAppContext, px, size};
use state::Action;
use state::model::TabPin;
use state::settings::SettingsPatch;
use state::splits::SplitSide;
use theme::FieldSurface;

use super::support::{Browser, SteppedClock, active_profile, send_msg};
use crate::UiHost as _;
use crate::look::Look;
use crate::msg::Msg;
use crate::pages::bookmarks::edits;
use crate::primitives::text_input::InputStyle;

const CARET_WIDTH: f32 = 1.5;
const PAGE_TOOLBAR_HEIGHT: f32 = 64.;

fn open_dark(cx: &mut TestAppContext) -> Browser {
    let browser = Browser::open(cx);
    appear(&browser, cx, "dark");
    browser
}

fn appear(browser: &Browser, cx: &mut TestAppContext, appearance: &str) {
    browser.patch(cx, SettingsPatch::new().set("appearance", appearance));
    browser.redraw(cx);
    let dark = browser.view(cx, |view| view.look().dark);
    assert_eq!(dark, appearance == "dark", "the window is {appearance}");
}

fn painted(
    browser: &Browser,
    cx: &mut TestAppContext,
    area: Bounds<Pixels>,
) -> (Vec<Hsla>, Vec<Hsla>) {
    let (quads, scale) = browser.update(cx, |_, window, _| {
        (window.painted_quads(), window.scale_factor())
    });
    let (mut carets, mut fills) = (Vec::new(), Vec::new());
    for quad in quads {
        let bounds = quad.bounds.map(|edge| px(edge.0 / scale));
        let Some(fill) = quad.background.as_solid() else {
            continue;
        };
        if !area.contains(&bounds.center()) {
            continue;
        }
        let caret = (bounds.size.width - px(CARET_WIDTH)).abs() < px(0.01);
        if caret && bounds.size.height > px(8.) {
            carets.push(fill);
        } else {
            fills.push(fill);
        }
    }
    (carets, fills)
}

fn page_inks(look: &Look) -> (Hsla, Hsla) {
    (look.p.caret, look.p.selection)
}

fn assert_follows(
    browser: &Browser,
    cx: &mut TestAppContext,
    field: &str,
    area: Bounds<Pixels>,
    inks: fn(&Look) -> (Hsla, Hsla),
) {
    let inks = |cx: &mut TestAppContext| browser.view(cx, |view| inks(view.look()));
    let (dark_caret, dark_selection) = inks(cx);
    browser.keys(cx, "cmd-a");
    browser.typed(cx, "words");
    browser.redraw(cx);
    assert_eq!(
        painted(browser, cx, area).0,
        [dark_caret],
        "{field}: dark caret"
    );

    appear(browser, cx, "light");
    let (light_caret, light_selection) = inks(cx);
    assert_ne!(dark_caret, light_caret);
    assert_eq!(
        painted(browser, cx, area).0,
        [light_caret],
        "{field}: light caret"
    );

    browser.keys(cx, "cmd-a");
    browser.redraw(cx);
    let (carets, fills) = painted(browser, cx, area);
    assert!(carets.is_empty(), "{field}: selected text has no caret");
    assert!(fills.contains(&light_selection), "{field}: light selection");
    assert!(
        dark_selection == light_selection || !fills.contains(&dark_selection),
        "{field}: the dark selection is gone"
    );
}

fn press_page_search(
    browser: &Browser,
    cx: &mut TestAppContext,
    page: &'static str,
) -> Bounds<Pixels> {
    let page = browser.drawn(cx, page);
    let toolbar = Bounds::new(page.origin, size(page.size.width, px(PAGE_TOOLBAR_HEIGHT)));
    browser.click_at(cx, toolbar.center());
    toolbar
}

fn press_dialog_field(
    browser: &Browser,
    cx: &mut TestAppContext,
    field: &'static str,
) -> Bounds<Pixels> {
    browser.click(cx, field);
    browser.drawn(cx, field)
}

#[gpui::test]
fn history_search_follows_the_appearance(cx: &mut TestAppContext) {
    let browser = open_dark(cx);
    browser.open_history_by_keyboard(cx);
    browser.redraw(cx);
    let area = press_page_search(&browser, cx, "history-page");
    assert_follows(&browser, cx, "History search", area, page_inks);
}

#[gpui::test]
fn downloads_search_follows_the_appearance(cx: &mut TestAppContext) {
    let browser = open_dark(cx);
    browser.new_tab(cx, "ardia://downloads");
    let area = press_page_search(&browser, cx, "downloads-page");
    assert_follows(&browser, cx, "Downloads search", area, page_inks);
}

#[gpui::test]
fn bookmarks_search_follows_the_appearance(cx: &mut TestAppContext) {
    let browser = open_dark(cx);
    browser.new_tab(cx, "ardia://bookmarks");
    let area = press_page_search(&browser, cx, "bookmarks-page");
    assert_follows(&browser, cx, "Bookmarks search", area, page_inks);
}

fn open_editor(cx: &mut TestAppContext) -> Browser {
    let browser = open_dark(cx);
    let profile = active_profile(&browser);
    edits::add_url_to_bar(
        browser.host.store(),
        &profile,
        "Alpha",
        "https://alpha.example/",
    )
    .expect("a bookmark");
    browser.new_tab(cx, "ardia://bookmarks");
    let row = browser.drawn(cx, "bookmark-row:Alpha").center();
    let mut visual = browser.visual(cx);
    visual.simulate_mouse_down(row, MouseButton::Right, Modifiers::none());
    visual.run_until_parked();
    browser.click(cx, "bookmark-menu:Edit…");
    browser
}

#[gpui::test]
fn the_bookmark_name_follows_the_appearance(cx: &mut TestAppContext) {
    let browser = open_editor(cx);
    let area = press_dialog_field(&browser, cx, "bookmark-dialog-field:Name");
    assert_follows(&browser, cx, "Name", area, page_inks);
}

#[gpui::test]
fn the_bookmark_url_follows_the_appearance(cx: &mut TestAppContext) {
    let browser = open_editor(cx);
    let area = press_dialog_field(&browser, cx, "bookmark-dialog-field:URL");
    assert_follows(&browser, cx, "URL", area, page_inks);
}

#[gpui::test]
fn the_new_folder_name_follows_the_appearance(cx: &mut TestAppContext) {
    let browser = open_dark(cx);
    browser.run(cx, "bookmarkPage");
    browser.click(cx, "bookmark-dialog-button:New Folder");
    let area = browser.drawn(cx, "bookmark-dialog-field:Folder name");
    assert_follows(&browser, cx, "Folder name", area, page_inks);
}

#[gpui::test]
fn search_tabs_follows_the_appearance(cx: &mut TestAppContext) {
    let browser = open_dark(cx);
    browser.new_tab(cx, "https://example.org/");
    browser.keys(cx, "cmd-shift-a");
    browser.redraw(cx);
    let area = browser.drawn(cx, "search-tabs");
    assert_follows(&browser, cx, "Search Tabs", area, |look| {
        (look.p.text, InputStyle::default().selection)
    });
}

#[gpui::test]
fn the_tab_overview_search_follows_the_appearance(cx: &mut TestAppContext) {
    let browser = open_dark(cx);
    browser.new_tab(cx, "https://example.org/");
    browser.run(cx, "tabOverview");
    browser.redraw(cx);
    let area = browser.drawn(cx, "tab-overview");
    assert_follows(&browser, cx, "Tab overview", area, |look| {
        (look.p.text, InputStyle::default().selection)
    });
}

#[gpui::test]
fn tile_letters_follow_the_appearance(cx: &mut TestAppContext) {
    let browser = open_dark(cx);
    let tab = browser.new_tab(cx, "https://example.org/");
    browser.set_pin(cx, &tab, Some(TabPin::TILE));
    send_msg(&browser, cx, Msg::TileLetters(Some(tab)));
    browser.redraw(cx);
    let area = browser.drawn(cx, "tile-letters");
    assert_follows(&browser, cx, "Tile Letters", area, |look| {
        (look.p.text, look.p.row_selected)
    });
}

#[gpui::test]
fn an_empty_split_follows_the_appearance(cx: &mut TestAppContext) {
    let _clock = SteppedClock::start();
    let browser = open_dark(cx);
    browser.new_tab(cx, "https://example.org/");
    browser.act(
        cx,
        Action::OpenSplitPane {
            window: browser.window.clone(),
            side: SplitSide::Right,
            url: None,
        },
    );
    browser.settle_split_motion(cx);
    let area = browser.drawn(cx, "split-empty-input");
    assert_follows(&browser, cx, "Empty split", area, |look| {
        let style = InputStyle::themed(look, FieldSurface::Field);
        (style.caret, style.selection)
    });
}
