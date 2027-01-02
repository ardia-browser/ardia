use std::sync::Arc;

use gpui::{AnyWindowHandle, Bounds, Pixels, TestAppContext, VisualTestContext, px, size};
use state::windows::WindowKind;
use theme::tokens::space;

use super::support::{Browser, OpenWindow, click_selector, leak, open_settings};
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

fn check_page_tab_scroll(
    cx: &mut TestAppContext,
    browser: &Browser,
    list_selector: &'static str,
    scroll_key: String,
    presses: usize,
) {
    let window: AnyWindowHandle = browser.handle.into();
    let scroll = crate::primitives::virtual_list::scroll_handle(scroll_key);
    let mut scrolled_down = false;
    let mut scrolled_up = false;
    let mut inside_hits = 0usize;
    for key in ["tab", "shift-tab"] {
        let start = scroll.offset().y;
        for press in 0..presses {
            cx.simulate_keystrokes(window, key);
            let list = shown(cx, window, list_selector).expect("the page list is drawn");
            let Some(ring) = shown(cx, window, "focus-ring") else {
                continue;
            };
            let control = ring.dilate(px(-FOCUS_RING_WIDTH));
            let in_list_x = control.left() >= list.left() && control.right() <= list.right();
            let below_header = control.top() >= list.top() - px(1.0);
            if in_list_x && below_header {
                inside_hits += 1;
                assert!(
                    control.top() >= list.top() && control.bottom() <= list.bottom(),
                    "{list_selector}: {key} {press} left {control:?} outside {list:?}"
                );
            }
            let now = scroll.offset().y;
            if key == "tab" && now < start {
                scrolled_down = true;
            }
            if key == "shift-tab" && now > start {
                scrolled_up = true;
            }
        }
    }
    assert!(inside_hits > 0, "{list_selector}: Tab entered the list");
    assert!(
        scrolled_down,
        "{list_selector}: Tab scrolled below-the-fold controls into view (hits={inside_hits}, bounds={:?}, max={:?}, offset={:?})",
        scroll.bounds(),
        scroll.max_offset(),
        scroll.offset()
    );
    assert!(
        scrolled_up,
        "{list_selector}: Shift+Tab scrolled controls back into view"
    );
}

#[gpui::test]
fn tab_keeps_below_the_fold_bookmarks_controls_in_view(cx: &mut TestAppContext) {
    let _linux = super::support::DrawnPlatform::on(cx, state::platform::Platform::Linux);
    let browser = Browser::open(cx);
    let window: AnyWindowHandle = browser.handle.into();
    resize(cx, window, 900.0, SHORT);
    let profile = super::support::active_profile(&browser);
    let store = browser.host.store();
    for ix in 0..45 {
        crate::pages::bookmarks::edits::add_url_to_bar(
            store,
            &profile,
            &format!("Item {ix}"),
            &format!("https://item-{ix}.example/"),
        )
        .unwrap();
    }
    browser.new_tab(cx, "ardia://bookmarks");
    browser.click(cx, "bookmark-row:Item 0");
    let select_all = if cfg!(target_os = "macos") {
        "cmd-a"
    } else {
        "ctrl-a"
    };
    cx.simulate_keystrokes(window, select_all);
    browser.redraw(cx);
    assert!(
        browser.bounds(cx, "bookmark-more-1").is_some(),
        "selecting all bookmarks exposes per-row actions across the list"
    );
    check_page_tab_scroll(
        cx,
        &browser,
        "bookmarks-list",
        format!("bookmarks-rows:{}", browser.active()),
        30,
    );
}

#[gpui::test]
fn tab_keeps_below_the_fold_history_controls_in_view(cx: &mut TestAppContext) {
    let _linux = super::support::DrawnPlatform::on(cx, state::platform::Platform::Linux);
    let browser = Browser::open(cx);
    let window: AnyWindowHandle = browser.handle.into();
    resize(cx, window, 900.0, SHORT);
    let profile = super::support::active_profile(&browser);
    for ix in 0..45 {
        browser.act(
            cx,
            state::Action::RecordVisit {
                profile: profile.clone(),
                url: format!("https://page-{ix}.example/"),
                title: format!("Page {ix}"),
                favicon: None,
            },
        );
    }
    browser.open_history_by_keyboard(cx);
    browser.redraw(cx);
    let first = browser.drawn(cx, "history-link-0");
    let mut visual = browser.visual(cx);
    visual.simulate_mouse_move(first.center(), None, gpui::Modifiers::none());
    visual.run_until_parked();
    browser.click(cx, "history-check-0");
    check_page_tab_scroll(
        cx,
        &browser,
        "history-list",
        format!("history-page:{}", browser.active()),
        30,
    );
}

#[gpui::test]
fn tab_keeps_below_the_fold_downloads_controls_in_view(cx: &mut TestAppContext) {
    let _linux = super::support::DrawnPlatform::on(cx, state::platform::Platform::Linux);
    let browser = Browser::open(cx);
    let window: AnyWindowHandle = browser.handle.into();
    resize(cx, window, 900.0, SHORT);
    for ix in 0..25 {
        browser.upsert_download(
            cx,
            state::downloads::Download {
                id: state::DownloadId::new(format!("item-{ix}")),
                url: format!("https://files.example/{ix}.zip"),
                filename: format!("archive-{ix}.zip"),
                path: format!("/tmp/nonexistent-archive-{ix}.zip"),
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
                start_time: Some(1_000.0 + ix as f64),
                file: None,
                tab: None,
                extra: Default::default(),
            },
        );
    }
    browser.new_tab(cx, "ardia://downloads");
    check_page_tab_scroll(
        cx,
        &browser,
        "downloads-list",
        format!("downloads-page:{}:{}", browser.window, browser.active()),
        80,
    );
}
