use std::sync::Arc;

use gpui::{AnyWindowHandle, Bounds, Pixels, TestAppContext, VisualTestContext, px, size};
use state::platform::Platform;
use state::windows::WindowKind;
use theme::tokens::space;

use super::support::{
    Browser, OpenWindow, active_profile, chord_on, click_selector, leak, open_settings,
};
use crate::host_data::ImportBrowser;
use crate::mock::MockUiHost;
use crate::primitives::controls::FOCUS_RING_WIDTH;
use crate::report::state::ReportView;
use crate::settings::TITLEBAR;
use crate::settings::panes::PANE_BOTTOM;
use crate::settings::rows::Pane;
use crate::sidebar::motion_clock;
use crate::{UiHost, bind_global_keybindings, open_import_window};

const SHORT: f32 = 420.0;

fn resize(cx: &mut TestAppContext, window: AnyWindowHandle, width: f32, height: f32) {
    cx.simulate_window_resize(window, size(px(width), px(height)));
    cx.run_until_parked();
}

fn shown(
    cx: &mut TestAppContext,
    window: AnyWindowHandle,
    selector: &'static str,
) -> Option<Bounds<Pixels>> {
    let mut visual = VisualTestContext::from_window(window, cx);
    visual.run_until_parked();
    visual.debug_bounds(selector)
}

fn hidden_stops(
    cx: &mut TestAppContext,
    window: AnyWindowHandle,
    view: &'static str,
    key: &str,
    presses: usize,
) -> Vec<(usize, Bounds<Pixels>, Bounds<Pixels>)> {
    let mut hidden = Vec::new();
    for press in 0..presses {
        cx.simulate_keystrokes(window, key);
        let view = shown(cx, window, view).expect("the scrolling view is drawn");
        let ring = shown(cx, window, "focus-ring").expect("the focused control draws its ring");
        let control = ring.dilate(px(-FOCUS_RING_WIDTH));
        if control.top() < view.top() || control.bottom() > view.bottom() {
            hidden.push((press, control, view));
        }
    }
    hidden
}

#[gpui::test]
fn tab_keeps_every_settings_control_between_the_title_bar_and_the_bottom_fade(
    cx: &mut TestAppContext,
) {
    let (_, handle) = open_settings(cx);
    let window: AnyWindowHandle = handle.into();
    resize(cx, window, 900.0, SHORT);
    let mut scrolled = 0;
    for pane in Pane::ALL {
        let selector = leak(format!("settings-pane:{}", pane.title()));
        click_selector(cx, window, selector);
        let offset =
            |cx: &mut TestAppContext| handle.read_view(cx, |view, _| view.scroll.offset().y);
        let start = offset(cx);
        for key in ["tab", "shift-tab"] {
            for press in 0..40 {
                cx.simulate_keystrokes(window, key);
                let view = shown(cx, window, "settings-content").expect("the page is drawn");
                let Some(ring) = shown(cx, window, "focus-ring") else {
                    continue;
                };
                let on_page = ring.left() >= view.left() && ring.top() >= view.top() + px(TITLEBAR);
                let in_nav_or_bar = ring.left() < view.left()
                    || ring.bottom() <= view.top() + px(TITLEBAR) && offset(cx) == px(0.);
                assert!(
                    in_nav_or_bar || on_page && ring.bottom() <= view.bottom() - px(PANE_BOTTOM),
                    "{pane:?}: {key} {press} left {ring:?} outside {view:?}"
                );
            }
            scrolled += usize::from(offset(cx) != start);
        }
    }
    assert!(scrolled > 0, "no page was long enough to scroll");
}

fn open_report(browser: &Browser) {
    browser.host.set_report(Some(ReportView {
        window: Some(browser.window.clone()),
        ..ReportView::default()
    }));
}

#[gpui::test]
fn tab_keeps_every_control_of_a_tall_sheet_on_screen(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    let window: AnyWindowHandle = browser.handle.into();
    resize(cx, window, 900.0, SHORT);
    open_report(&browser);
    browser.redraw(cx);
    assert!(shown(cx, window, "report-sheet").is_some());
    for key in ["tab", "shift-tab"] {
        assert_eq!(
            hidden_stops(cx, window, "report-sheet-scroll", key, 24),
            Vec::new(),
            "{key} left the keyboard on a control outside the sheet"
        );
    }
}

#[gpui::test]
fn a_reopened_sheet_starts_at_its_top_with_the_focused_field_in_view(cx: &mut TestAppContext) {
    motion_clock::step_by_hand();
    let browser = Browser::open(cx);
    let window: AnyWindowHandle = browser.handle.into();
    resize(cx, window, 900.0, SHORT);
    open_report(&browser);
    browser.redraw(cx);
    let first = shown(cx, window, "focus-ring").expect("the title has the keyboard");
    let title = browser
        .update(cx, |_, window, cx| window.focused(cx))
        .expect("a focused title");
    cx.simulate_keystrokes(window, "tab tab tab tab");
    browser.redraw(cx);
    browser.update(cx, |_, window, cx| window.focus(&title, cx));
    browser.redraw(cx);
    assert_ne!(
        shown(cx, window, "focus-ring"),
        Some(first),
        "Tab scrolled the sheet before it closed"
    );
    browser.host.set_report(None);
    browser.redraw(cx);
    motion_clock::advance(std::time::Duration::from_secs(2));
    browser.redraw(cx);
    assert!(
        shown(cx, window, "report-sheet").is_none(),
        "the sheet closed"
    );
    open_report(&browser);
    browser.redraw(cx);
    assert_eq!(shown(cx, window, "focus-ring"), Some(first));
    motion_clock::run_freely();
}

#[gpui::test]
fn tab_keeps_every_import_control_between_the_scroll_edges(cx: &mut TestAppContext) {
    cx.update(bind_global_keybindings);
    let host = MockUiHost::fresh();
    host.open_window(WindowKind::Main, Some("https://example.com"))
        .expect("a main window");
    let kinds = [
        "bookmarks",
        "history",
        "passwords",
        "cookies",
        "autofill",
        "tabs",
        "favorites",
        "linkRules",
        "archive",
        "extensions",
    ]
    .map(str::to_owned)
    .to_vec();
    let browsers = ["chrome", "arc", "zen", "brave", "firefox"].map(|id| ImportBrowser {
        id: id.into(),
        name: id.to_uppercase(),
        kinds: kinds.clone(),
        ..Default::default()
    });
    host.set_import_browsers(Some(browsers.to_vec()));
    let shared: Arc<dyn UiHost> = host;
    let window: AnyWindowHandle = cx
        .update(|cx| open_import_window(shared, cx))
        .expect("import opens");
    resize(cx, window, 640.0, 360.0);
    let start_view = shown(cx, window, "import-body").expect("the import body is drawn");
    let start_first = shown(cx, window, "import-source:chrome").expect("first source is drawn");
    let start_last = shown(cx, window, "import-data:extensions").expect("last kind is drawn");
    assert!(
        start_last.bottom() > start_view.bottom(),
        "the last import checkbox starts below the viewport so Tab must scroll to reveal it"
    );
    let edge = px(space::XL);
    let mut scrolled = false;
    let mut saw_last = false;
    for key in ["tab", "shift-tab"] {
        for press in 0..24 {
            cx.simulate_keystrokes(window, key);
            let view = shown(cx, window, "import-body").expect("the import body is drawn");
            let ring = shown(cx, window, "focus-ring").expect("the focused control draws its ring");
            let control = ring.dilate(px(-FOCUS_RING_WIDTH));
            let in_footer = ["import-file", "import-cancel", "import-start"]
                .into_iter()
                .filter_map(|id| shown(cx, window, id))
                .any(|button| {
                    (control.top() - button.top()).abs() < px(1.0)
                        && (control.left() - button.left()).abs() < px(1.0)
                });
            if !in_footer {
                assert!(
                    ring.top() >= view.top() + edge - px(1.0)
                        && ring.bottom() <= view.bottom() - edge + px(1.0),
                    "{key} {press} left {ring:?} outside {view:?} (edge {edge:?})"
                );
                if let Some(last) = shown(cx, window, "import-data:extensions")
                    && (control.top() - last.top()).abs() < px(2.0)
                    && (control.left() - last.left()).abs() < px(2.0)
                {
                    saw_last = true;
                }
            }
            if let Some(first) = shown(cx, window, "import-source:chrome")
                && (first.top() - start_first.top()).abs() > px(1.0)
            {
                scrolled = true;
            }
        }
    }
    assert!(scrolled, "Tab scrolled the import body");
    assert!(
        saw_last,
        "Tab reached and revealed the last import checkbox"
    );
}

const LISTED: usize = 16;
const MOST_STOPS: usize = 60;

fn rows(control: &str) -> Vec<&'static str> {
    (0..LISTED)
        .map(|ix| leak(format!("{control}{ix}")))
        .collect()
}

fn add_bookmarks(browser: &Browser) {
    let profile = active_profile(browser);
    for ix in 0..LISTED {
        let (title, url) = (format!("Page {ix}"), format!("https://page-{ix}.example/"));
        crate::pages::bookmarks::edits::add_url_to_bar(
            browser.host.store(),
            &profile,
            &title,
            &url,
        )
        .expect("the bookmark is added");
    }
}

fn add_a_visit_a_day(browser: &Browser, cx: &mut TestAppContext) {
    const DAY_MS: i64 = 86_400_000;
    let now = state::store::now_ms();
    let entries = (0..LISTED)
        .map(|ix| {
            let visited = now - ix as i64 * DAY_MS;
            state::history::HistoryEntry {
                url: format!("https://page-{ix}.example/"),
                title: format!("Page {ix}"),
                favicon: None,
                visits: 1,
                last_visit: visited,
                visit_times: vec![visited],
                earlier_visit: None,
            }
        })
        .collect();
    let profile = active_profile(browser);
    browser.act(cx, state::Action::ReplaceHistory { profile, entries });
}

fn tab_walks_down_and_back_up(
    cx: &mut TestAppContext,
    browser: &Browser,
    list: &'static str,
    controls: &[&'static str],
) {
    let window: AnyWindowHandle = browser.handle.into();
    let view = shown(cx, window, list).expect("the list is drawn");
    let down = controls.iter().map(|control| ("tab", *control));
    let up = controls.iter().rev().map(|control| ("shift-tab", *control));
    for (key, control) in down.chain(up.skip(1)) {
        let ring = (0..MOST_STOPS).find_map(|_| {
            cx.simulate_keystrokes(window, key);
            let ring = shown(cx, window, "focus-ring")?;
            shown(cx, window, control)?
                .contains(&ring.center())
                .then_some(ring)
        });
        let ring = ring.unwrap_or_else(|| panic!("{key} never reached {control}"));
        assert!(
            ring.top() >= view.top() && ring.bottom() <= view.bottom(),
            "{key} left {control} at {ring:?}, outside {view:?}"
        );
    }
}

#[gpui::test]
fn tab_keeps_every_bookmark_button_in_view(cx: &mut TestAppContext) {
    let browser = Browser::open_on(cx, Platform::Linux);
    let window: AnyWindowHandle = browser.handle.into();
    resize(cx, window, 900.0, SHORT);
    add_bookmarks(&browser);
    browser.new_tab(cx, "ardia://bookmarks");
    browser.click(cx, "bookmark-row:Page 0");
    cx.simulate_keystrokes(window, &chord_on(Platform::current(), "cmd-a"));
    tab_walks_down_and_back_up(cx, &browser, "bookmarks-list", &rows("bookmark-more-"));
}

#[gpui::test]
fn tab_keeps_every_history_checkbox_in_view_across_days(cx: &mut TestAppContext) {
    let browser = Browser::open_on(cx, Platform::Linux);
    resize(cx, browser.handle.into(), 900.0, SHORT);
    add_a_visit_a_day(&browser, cx);
    browser.new_tab(cx, "ardia://history");
    let first = browser.drawn(cx, "history-link-0").center();
    let mut visual = browser.visual(cx);
    visual.simulate_mouse_move(first, None, gpui::Modifiers::none());
    visual.run_until_parked();
    browser.click(cx, "history-check-0");
    tab_walks_down_and_back_up(cx, &browser, "history-list", &rows("history-check-"));
}

#[gpui::test]
fn tab_keeps_every_download_button_in_view(cx: &mut TestAppContext) {
    let browser = Browser::open_on(cx, Platform::Windows);
    resize(cx, browser.handle.into(), 900.0, SHORT);
    for ix in 0..LISTED {
        browser.upsert_download(
            cx,
            state::downloads::Download {
                id: state::DownloadId::new(ix.to_string()),
                url: format!("https://files.example/{ix}.zip"),
                filename: format!("{ix}.zip"),
                path: String::new(),
                state: state::downloads::DownloadState::Downloading,
                failure_reason: None,
                paused: false,
                dangerous: None,
                received: 40.0,
                total: 100.0,
                speed: 0.0,
                mime_type: "application/zip".into(),
                profile: None,
                off_the_record: None,
                staging: None,
                start_time: Some((LISTED - ix) as f64),
                file: None,
                tab: None,
                extra: Default::default(),
            },
        );
    }
    browser.new_tab(cx, "ardia://downloads");
    tab_walks_down_and_back_up(cx, &browser, "downloads-list", &rows("download-more-"));
}

#[gpui::test]
fn tab_leaves_a_page_search_field_only_where_tab_moves_through_the_window(cx: &mut TestAppContext) {
    for platform in [Platform::Mac, Platform::Linux, Platform::Windows] {
        for address in ["ardia://bookmarks", "ardia://history", "ardia://downloads"] {
            let browser = Browser::open_on(cx, platform);
            browser.new_tab(cx, address);
            browser.click(cx, "page-search");
            browser.typed(cx, "page");
            let focused =
                |cx: &mut TestAppContext| browser.update(cx, |_, window, cx| window.focused(cx));
            let search = focused(cx).expect("the search field is focused");
            browser.keys(cx, "tab");
            let stayed = focused(cx) == Some(search);
            assert_eq!(stayed, platform.is_mac(), "{platform:?} {address}");
            if stayed {
                browser.update(cx, |_, window, _| window.activate_a11y_for_tests());
                browser.redraw(cx);
                let tree = browser.update(cx, |_, window, _| window.a11y_tree_for_tests());
                let tree = tree.expect("an accessibility tree");
                let node = tree.nodes.iter().find(|(id, _)| *id == tree.focus);
                let text = node.and_then(|(_, node)| node.value());
                assert_eq!(text, Some("page"), "Tab typed into {address}'s search");
            }
        }
    }
}
