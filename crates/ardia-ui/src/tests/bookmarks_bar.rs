use ardia_state::groups::GroupColor;
use ardia_state::settings::SettingsPatch;
use ardia_state::{Action, BookmarkId, GroupPatch, ProfileId};
use std::sync::Arc;

use gpui::{TestAppContext, VisualTestContext};

use super::sidebar_peek_holds::{hide_sidebar, peek_out, put_sidebar_on};
use super::support::Browser;
use crate::UiHost;
use crate::pages::bookmarks::edits;

fn profile(browser: &Browser) -> ProfileId {
    browser
        .state()
        .tab(browser.active().as_str())
        .unwrap()
        .profile_id
        .clone()
}

fn show_bar(browser: &Browser, cx: &mut TestAppContext) {
    browser.act(
        cx,
        Action::UpdateSettings {
            patch: SettingsPatch::new().set("bookmarksBar", "always"),
            from_sync: false,
        },
    );
}

fn seed(browser: &Browser) -> BookmarkId {
    let profile = profile(browser);
    let store = browser.host.store();
    edits::add_url_to_bar(store, &profile, "Alpha", "https://alpha.example/").unwrap();
    edits::add_url_to_bar(store, &profile, "Beta", "https://beta.example/").unwrap();
    let folder = edits::add_folder_to_bar(store, &profile, "Work").unwrap();
    edits::add_url(
        store,
        &profile,
        &folder,
        None,
        "Inside",
        "https://inside.example/",
    )
    .unwrap();
    let other = store.snapshot().bookmarks_of(&profile).unwrap().other();
    edits::add_url(
        store,
        &profile,
        &other,
        None,
        "Elsewhere",
        "https://else.example/",
    )
    .unwrap();
    folder
}

fn bar_titles(browser: &Browser) -> Vec<String> {
    let state = browser.state();
    let tree = state.bookmarks_of(&profile(browser)).unwrap();
    tree.children(tree.bar().as_str())
        .iter()
        .map(|id| tree.get(id.as_str()).unwrap().title().to_owned())
        .collect()
}

#[gpui::test]
fn the_bar_shows_items_and_other_bookmarks_under_the_toolbar(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    assert!(browser.bounds(cx, "bookmarks-bar").is_none());
    seed(&browser);
    show_bar(&browser, cx);
    let bar = browser.bounds(cx, "bookmarks-bar").expect("the bar");
    let toolbar = browser.bounds(cx, "toolbar").expect("the toolbar");
    assert!(bar.top() >= toolbar.bottom() - gpui::px(1.));
    assert!(browser.bounds(cx, "bookmarks-bar-item:Alpha").is_some());
    assert!(browser.bounds(cx, "bookmarks-bar-item:Work").is_some());
}

#[gpui::test]
fn folders_open_cascading_menus_with_open_all(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    seed(&browser);
    show_bar(&browser, cx);
    browser.click(cx, "bookmarks-bar-item:Work");
    assert!(browser.bounds(cx, "bookmark-folder-menu:0").is_some());
    assert!(browser.bounds(cx, "bookmark-folder-row:Inside").is_some());
    assert!(
        browser
            .bounds(cx, "bookmark-folder-action:Open All in New Tabs")
            .is_some()
    );
    let tabs = browser.tab_count();
    browser.click(cx, "bookmark-folder-action:Open All in New Tabs");
    assert_eq!(browser.tab_count(), tabs + 1);
    let closed = cx.update(|cx| {
        crate::bookmarks_bar::ui_for(&browser.window, cx)
            .read(cx)
            .panels
            .is_empty()
    });
    assert!(closed, "the menu starts closing");
}

#[gpui::test]
fn clicking_a_bar_bookmark_opens_it_in_the_tab(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    seed(&browser);
    show_bar(&browser, cx);
    let tab = browser.active();
    browser.click(cx, "bookmarks-bar-item:Alpha");
    assert_eq!(
        browser.state().tab(tab.as_str()).unwrap().url,
        "https://alpha.example/"
    );
}

#[gpui::test]
fn clicking_a_bar_bookmark_on_a_top_app_opens_a_new_tab_and_keeps_the_tile(
    cx: &mut TestAppContext,
) {
    let browser = Browser::open(cx);
    seed(&browser);
    show_bar(&browser, cx);
    let tile = browser.new_tab(cx, "https://tile.example/");
    browser.act(
        cx,
        Action::PinTabs {
            tabs: vec![tile.clone()],
            pin: Some(ardia_state::model::TabPin::TILE),
        },
    );
    assert_eq!(browser.active(), tile, "the Top App is the active tab");
    let before = browser
        .state()
        .window(browser.window.as_str())
        .unwrap()
        .tab_ids
        .len();
    browser.click(cx, "bookmarks-bar-item:Alpha");
    let state = browser.state();
    assert_eq!(
        state.tab(tile.as_str()).unwrap().url,
        "https://tile.example/"
    );
    assert_eq!(
        state.window(browser.window.as_str()).unwrap().tab_ids.len(),
        before + 1
    );
    let opened = browser.active();
    assert_ne!(opened, tile);
    assert_eq!(
        state.tab(opened.as_str()).unwrap().url,
        "https://alpha.example/"
    );
    assert!(!state.in_pinned_container(opened.as_str()));
}

fn drag_alpha_past_work(browser: &Browser, cx: &mut TestAppContext) {
    let alpha = browser.bounds(cx, "bookmarks-bar-item:Alpha").unwrap();
    let work = browser.bounds(cx, "bookmarks-bar-item:Work").unwrap();
    let to = gpui::point(work.right() - gpui::px(2.), work.center().y);
    let mut visual = VisualTestContext::from_window(browser.handle.into(), cx);
    visual.simulate_mouse_down(
        alpha.center(),
        gpui::MouseButton::Left,
        gpui::Modifiers::none(),
    );
    for step in 1..=8 {
        let t = step as f32 / 8.0;
        let at = gpui::point(
            alpha.center().x + (to.x - alpha.center().x) * t,
            alpha.center().y,
        );
        visual.simulate_mouse_move(at, Some(gpui::MouseButton::Left), gpui::Modifiers::none());
    }
    visual.simulate_mouse_up(to, gpui::MouseButton::Left, gpui::Modifiers::none());
    visual.run_until_parked();
    assert_eq!(bar_titles(browser), ["Beta", "Work", "Alpha"]);
}

#[gpui::test]
fn dragging_on_the_bar_reorders(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    seed(&browser);
    show_bar(&browser, cx);
    drag_alpha_past_work(&browser, cx);
}

fn check_folder_menu_cover(cx: &mut TestAppContext, into_folder: bool) {
    use crate::bookmarks_bar::{Panel, fit};

    let browser = Browser::open(cx);
    let work = seed(&browser);
    let deeper = edits::add_folder(
        browser.host.store(),
        &profile(&browser),
        &work,
        None,
        "Deeper",
    )
    .unwrap();
    show_bar(&browser, cx);
    browser.click(cx, "bookmarks-bar-item:Work");
    let source = browser.bounds(cx, "bookmarks-bar-item:Alpha").unwrap();
    let ui = cx.update(|cx| crate::bookmarks_bar::ui_for(&browser.window, cx));
    let root = cx.update(|cx| ui.read(cx).panels[0].clone());
    let mut visual = VisualTestContext::from_window(browser.handle.into(), cx);
    visual.simulate_mouse_down(
        source.center(),
        gpui::MouseButton::Left,
        gpui::Modifiers::none(),
    );
    visual.simulate_mouse_move(
        source.center() + gpui::point(gpui::px(12.), gpui::px(0.)),
        Some(gpui::MouseButton::Left),
        gpui::Modifiers::none(),
    );
    visual.run_until_parked();
    cx.update(|cx| {
        ui.update(cx, |ui, cx| {
            ui.open_panel(root, true);
            cx.notify();
        })
    });
    browser.redraw(cx);
    let target = browser.bounds(cx, "bookmark-folder-row:Deeper").unwrap();
    let at = if into_folder {
        target.center()
    } else {
        gpui::point(target.center().x, target.top() + gpui::px(2.))
    };
    let mut visual = VisualTestContext::from_window(browser.handle.into(), cx);
    visual.simulate_mouse_move(at, Some(gpui::MouseButton::Left), gpui::Modifiers::none());
    visual.run_until_parked();
    browser
        .handle
        .update(cx, |_, window, cx| window.simulate_next_frame(cx))
        .unwrap();
    browser.redraw(cx);
    assert!(cx.update(|cx| cx.has_active_drag()));
    let expected = if into_folder {
        fit::Spot::Into(deeper.clone())
    } else {
        fit::Spot::Slot {
            parent: work,
            slot: 1,
        }
    };
    assert_eq!(cx.update(|cx| ui.read(cx).spot.clone()), Some(expected));
    cx.update(|cx| {
        ui.update(cx, |ui, cx| {
            ui.open_panel(
                Panel {
                    key: deeper.to_string(),
                    parent: deeper.clone(),
                    from: 0,
                    anchor: fit::Rect {
                        x: crate::scale::points(at.x) - 100.,
                        y: crate::scale::points(at.y),
                        w: 0.,
                        h: 0.,
                    },
                    level: 1,
                },
                false,
            );
            cx.notify();
        })
    });
    browser.redraw(cx);
    browser
        .handle
        .update(cx, |_, window, cx| window.simulate_next_frame(cx))
        .unwrap();
    browser.redraw(cx);
    assert!(
        browser
            .bounds(cx, "bookmark-folder-menu:1")
            .unwrap()
            .contains(&at)
    );
    assert!(
        cx.update(|cx| ui.read(cx).spot.is_none()),
        "an overlay arriving without a move clears the covered folder menu's {into_folder:?} drop"
    );
    let mut visual = VisualTestContext::from_window(browser.handle.into(), cx);
    visual.simulate_mouse_up(at, gpui::MouseButton::Left, gpui::Modifiers::none());
    visual.run_until_parked();
}

#[gpui::test]
fn folder_menu_slot_clears_when_a_menu_covers_a_still_pointer(cx: &mut TestAppContext) {
    check_folder_menu_cover(cx, false);
}

#[gpui::test]
fn folder_menu_ring_clears_when_a_menu_covers_a_still_pointer(cx: &mut TestAppContext) {
    check_folder_menu_cover(cx, true);
}

#[gpui::test]
fn bookmark_page_shows_the_added_dialog(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    browser
        .handle
        .update(cx, |view, window, cx| {
            view.run_command("bookmarkPage", window, cx)
        })
        .unwrap();
    cx.run_until_parked();
    assert!(browser.bounds(cx, "bookmark-dialog").is_some());
    assert!(browser.bounds(cx, "bookmark-folder-picker").is_some());
    assert_eq!(bar_titles(&browser).len(), 1);
    browser.click(cx, "bookmark-dialog-button:Remove");
    assert!(browser.bounds(cx, "bookmark-dialog").is_none());
    assert!(bar_titles(&browser).is_empty());
}

#[gpui::test]
fn the_toolbar_star_opens_the_bookmark_dialog_to_add_and_to_edit(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    for (key, value) in [("addressBar", "toolbar"), ("addressBarButtons", "always")] {
        browser.act(
            cx,
            Action::UpdateSettings {
                patch: SettingsPatch::new().set(key, value),
                from_sync: false,
            },
        );
    }
    browser.new_tab(cx, SOLO);
    browser.redraw(cx);
    let star_label = |title: &str| {
        crate::content::find_bar::with_shortcut(
            title,
            crate::keybindings::hint(&browser.state(), "bookmarkPage"),
        )
        .to_string()
    };
    assert!(browser.bounds(cx, "url-bookmark").is_some());
    assert!(spoken_buttons(&browser, cx).contains(&star_label("Bookmark This Page")));

    browser.click(cx, "url-bookmark");
    browser.redraw(cx);
    assert!(
        browser
            .bounds(cx, "bookmark-dialog-title:Bookmark Added")
            .is_some(),
        "the star opens the Bookmark Added dialog"
    );
    let added = bar_node(&browser, SOLO);
    browser.click(cx, "bookmark-dialog-button:Done");
    browser.redraw(cx);
    assert!(browser.bounds(cx, "bookmark-dialog").is_none());
    assert!(spoken_buttons(&browser, cx).contains(&star_label("Edit Bookmark")));

    browser.click(cx, "url-bookmark");
    browser.redraw(cx);
    assert!(
        browser
            .bounds(cx, "bookmark-dialog-title:Edit Bookmark")
            .is_some(),
        "the star on a bookmarked page opens the Edit Bookmark dialog"
    );
    assert!(
        browser
            .bounds(cx, "bookmark-dialog-button:Remove")
            .is_some()
    );
    assert_eq!(
        bar_node(&browser, SOLO).id(),
        added.id(),
        "clicking the star again keeps the bookmark"
    );
    assert_eq!(bar_titles(&browser).len(), 1);
}

fn star_pane_left_of_middle(browser: &Browser, cx: &mut TestAppContext) -> bool {
    browser.redraw(cx);
    let split = browser.bounds(cx, "split-view").expect("the split");
    let star = browser.bounds(cx, "url-bookmark").expect("a pane's star");
    star.center().x < split.center().x
}

#[gpui::test]
fn the_star_on_an_inactive_split_pane_bookmarks_that_pane(cx: &mut TestAppContext) {
    const LEFT: &str = "https://left.example/";
    const RIGHT: &str = "https://right.example/";
    let browser = Browser::open(cx);
    browser.act(
        cx,
        Action::UpdateSettings {
            patch: SettingsPatch::new().set("addressBarButtons", "always"),
            from_sync: false,
        },
    );
    let left = browser.new_tab(cx, LEFT);
    let right = browser.new_tab(cx, RIGHT);
    browser.act(
        cx,
        Action::SplitTabs {
            tabs: vec![left.clone(), right.clone()],
            orientation: ardia_state::model::Orientation::Horizontal,
        },
    );
    browser.redraw(cx);
    let window: gpui::AnyWindowHandle = browser.handle.into();
    let stars = window
        .update(cx, |_, window, _| window.debug_bounds_count("url-bookmark"))
        .expect("the window is open");
    assert_eq!(stars, 2, "each split pane shows its own star");

    browser.act(cx, Action::ActivateTab { tab: left.clone() });
    let (clicked, url, other, other_url) = if star_pane_left_of_middle(&browser, cx) {
        browser.act(cx, Action::ActivateTab { tab: right.clone() });
        (left, LEFT, right, RIGHT)
    } else {
        (right, RIGHT, left, LEFT)
    };
    assert_eq!(
        star_pane_left_of_middle(&browser, cx),
        url == LEFT,
        "the star under test stays on the inactive pane"
    );
    assert_eq!(browser.active(), other);

    browser.click(cx, "url-bookmark");
    browser.redraw(cx);
    assert!(
        browser
            .bounds(cx, "bookmark-dialog-title:Bookmark Added")
            .is_some()
    );
    assert_eq!(browser.active(), clicked, "the clicked pane becomes active");
    let state = browser.state();
    let tree = state.bookmarks_of(&profile(&browser)).unwrap();
    assert!(
        tree.find_url(url).is_some(),
        "the clicked pane's page is saved"
    );
    assert!(
        tree.find_url(other_url).is_none(),
        "the other pane's page is not saved"
    );
}

fn split_two(
    cx: &mut TestAppContext,
    orientation: ardia_state::model::Orientation,
    settings: SettingsPatch,
) -> (Browser, [ardia_state::TabId; 2]) {
    let browser = Browser::open(cx);
    browser.act(
        cx,
        Action::UpdateSettings {
            patch: settings,
            from_sync: false,
        },
    );
    let first = browser.new_tab(cx, "https://first.example/");
    let second = browser.new_tab(cx, "https://second.example/");
    browser.act(
        cx,
        Action::SplitTabs {
            tabs: vec![first.clone(), second.clone()],
            orientation,
        },
    );
    browser.redraw(cx);
    (browser, [first, second])
}

fn toolbar_star() -> SettingsPatch {
    SettingsPatch::new()
        .set("addressBar", "toolbar")
        .set("addressBarButtons", "always")
}

fn run_layer_command(
    browser: &Browser,
    cx: &mut TestAppContext,
    command: &'static str,
    case: &str,
) -> gpui::Bounds<gpui::Pixels> {
    browser
        .handle
        .update(cx, |view, window, cx| view.run_command(command, window, cx))
        .unwrap();
    cx.run_until_parked();
    browser.redraw(cx);
    browser
        .bounds(cx, "bookmark-dialog")
        .unwrap_or_else(|| panic!("{case}: {command} opened no dialog"))
}

fn window_size(browser: &Browser, cx: &mut TestAppContext) -> gpui::Size<gpui::Pixels> {
    browser
        .handle
        .update(cx, |_, window, _| window.bounds().size)
        .unwrap()
}

fn assert_dialog_inside_window(
    browser: &Browser,
    cx: &mut TestAppContext,
    dialog: gpui::Bounds<gpui::Pixels>,
    case: &str,
) {
    let window = window_size(browser, cx);
    assert!(
        dialog.left() >= gpui::px(0.)
            && dialog.top() >= gpui::px(0.)
            && dialog.right() <= window.width
            && dialog.bottom() <= window.height,
        "{case}: the dialog at {dialog:?} leaves the window {window:?}"
    );
}

fn close_dialog(browser: &Browser, cx: &mut TestAppContext) {
    browser.click(cx, "bookmark-dialog-button:Remove");
    browser.redraw(cx);
    assert!(browser.bounds(cx, "bookmark-dialog").is_none());
}

fn bookmark_from_each_pane(cx: &mut TestAppContext, orientation: ardia_state::model::Orientation) {
    use crate::bookmarks_bar::dialog::RIGHT_INSET;
    let (browser, tabs) = split_two(cx, orientation, toolbar_star());
    let split = browser.bounds(cx, "split-view").expect("the split");
    let mut rings = Vec::new();
    for (tab, case) in tabs.into_iter().zip(["first pane", "second pane"]) {
        let case = format!("{orientation:?} split, {case}");
        browser.act(cx, Action::ActivateTab { tab });
        browser.redraw(cx);
        let ring = browser
            .bounds(cx, "split-focus-ring")
            .unwrap_or_else(|| panic!("{case}: the active pane's focus ring"));
        let dialog = run_layer_command(&browser, cx, "bookmarkPage", &case);
        let inset = ring.right() - dialog.right();
        assert!(
            inset >= gpui::px(0.) && inset <= gpui::px(RIGHT_INSET + 8.),
            "{case}: the dialog at {dialog:?} does not hang from the right of the active pane {ring:?}"
        );
        let drop = dialog.top() - ring.top();
        assert!(
            drop > gpui::px(0.) && drop < gpui::px(96.),
            "{case}: the dialog at {dialog:?} does not hang from the active pane's toolbar {ring:?}"
        );
        assert_dialog_inside_window(&browser, cx, dialog, &case);
        close_dialog(&browser, cx);
        rings.push(ring);
    }
    assert!(
        rings[0].right() < split.right() - gpui::px(1.)
            || rings[1].top() > split.top() + gpui::px(1.),
        "{orientation:?} split: the panes {rings:?} do not divide the split {split:?}"
    );
}

#[gpui::test]
fn the_bookmark_dialog_hangs_from_the_active_side_by_side_pane(cx: &mut TestAppContext) {
    bookmark_from_each_pane(cx, ardia_state::model::Orientation::Horizontal);
}

#[gpui::test]
fn the_bookmark_dialog_hangs_from_the_active_stacked_pane(cx: &mut TestAppContext) {
    bookmark_from_each_pane(cx, ardia_state::model::Orientation::Vertical);
}

#[gpui::test]
fn bookmark_all_tabs_stays_at_the_window_corner_from_a_lower_split_pane(cx: &mut TestAppContext) {
    use crate::bookmarks_bar::dialog::RIGHT_INSET;
    let case = "Bookmark All Tabs from the lower pane";
    let (browser, [_, lower]) = split_two(
        cx,
        ardia_state::model::Orientation::Vertical,
        toolbar_star(),
    );
    seed(&browser);
    let split = browser.bounds(cx, "split-view").expect("the split");
    browser.act(cx, Action::ActivateTab { tab: lower });
    browser.redraw(cx);
    let ring = browser
        .bounds(cx, "split-focus-ring")
        .expect("the lower pane's focus ring");
    assert!(
        ring.top() > split.top() + gpui::px(1.),
        "{case}: the lower pane is active"
    );
    let dialog = run_layer_command(&browser, cx, "bookmarkAllTabs", case);
    let inset = split.right() - dialog.right();
    assert!(
        inset >= gpui::px(0.) && inset <= gpui::px(RIGHT_INSET + 8.),
        "{case}: the dialog at {dialog:?} does not hang from the card's right edge {split:?}"
    );
    assert!(
        dialog.top() <= split.top() && dialog.top() < ring.top(),
        "{case}: the dialog at {dialog:?} left the window toolbar for the lower pane {ring:?}"
    );
    assert_dialog_inside_window(&browser, cx, dialog, case);
}

#[gpui::test]
fn a_narrow_split_window_without_a_sidebar_keeps_the_dialog_on_screen(cx: &mut TestAppContext) {
    let (browser, tabs) = split_two(
        cx,
        ardia_state::model::Orientation::Horizontal,
        toolbar_star(),
    );
    browser
        .handle
        .update(cx, |view, window, cx| {
            view.handle(crate::msg::Msg::command("toggleSidebar"), window, cx);
            view.dock.snap(0.0);
        })
        .unwrap();
    let visual = VisualTestContext::from_window(browser.handle.into(), cx);
    visual.simulate_resize(gpui::size(gpui::px(500.0), gpui::px(640.0)));
    visual.run_until_parked();
    browser.redraw(cx);
    assert_eq!(window_size(&browser, cx).width, gpui::px(500.0));
    for (tab, case) in tabs
        .into_iter()
        .zip(["narrow left pane", "narrow right pane"])
    {
        browser.act(cx, Action::ActivateTab { tab });
        browser.redraw(cx);
        let ring = browser
            .bounds(cx, "split-focus-ring")
            .unwrap_or_else(|| panic!("{case}: the active pane's focus ring"));
        assert!(
            ring.size.width < gpui::px(crate::bookmarks_bar::dialog::ADDED_WIDTH),
            "{case}: the pane {ring:?} is narrower than the dialog"
        );
        let dialog = run_layer_command(&browser, cx, "bookmarkPage", case);
        assert_dialog_inside_window(&browser, cx, dialog, case);
        assert!(
            dialog.top() > ring.top(),
            "{case}: the dialog at {dialog:?} rose above the pane {ring:?}"
        );
        close_dialog(&browser, cx);
    }
}

fn bookmark_each_stacked_pane(
    cx: &mut TestAppContext,
    settings: SettingsPatch,
    label: &str,
) -> (
    Browser,
    Vec<(ardia_state::TabId, gpui::Bounds<gpui::Pixels>)>,
) {
    let (browser, tabs) = split_two(cx, ardia_state::model::Orientation::Vertical, settings);
    let mut placed = Vec::new();
    for (tab, pane) in tabs.into_iter().zip(["top pane", "bottom pane"]) {
        let case = format!("{label}, {pane}");
        browser.act(cx, Action::ActivateTab { tab: tab.clone() });
        browser.redraw(cx);
        let dialog = run_layer_command(&browser, cx, "bookmarkPage", &case);
        assert_dialog_inside_window(&browser, cx, dialog, &case);
        close_dialog(&browser, cx);
        placed.push((tab, dialog));
    }
    (browser, placed)
}

fn card_pane(
    browser: &Browser,
    cx: &mut TestAppContext,
    tab: &ardia_state::TabId,
) -> (
    crate::window::layout::ChromeLayout,
    crate::window::layout::Rect,
) {
    let layout = browser.view(cx, |view| view.layout.expect("a laid out window"));
    let state = browser.state();
    let split = state.split_of(tab.as_str()).expect("the split");
    let page = layout.page();
    let rect =
        crate::content::split_view::pane_rects(split, page.w, page.h, layout.frame.split_gap)
            .into_iter()
            .find(|(id, _)| id == tab)
            .map(|(_, rect)| rect)
            .expect("the pane");
    (layout, rect)
}

#[gpui::test]
fn minimalism_split_panes_hang_the_dialog_from_their_own_top_with_no_toolbar(
    cx: &mut TestAppContext,
) {
    use crate::bookmarks_bar::dialog::{BELOW_TOOLBAR, RIGHT_INSET};
    use crate::scale::points;
    let (browser, placed) = bookmark_each_stacked_pane(
        cx,
        SettingsPatch::new().set("minimalismMode", true),
        "minimalism",
    );
    assert!(browser.state().settings.minimalism_mode, "minimalism is on");
    assert!(
        browser.bounds(cx, "url-bookmark").is_none(),
        "minimalism shows no toolbar star"
    );
    let (bottom_tab, dialog) = &placed[1];
    let (layout, rect) = card_pane(&browser, cx, bottom_tab);
    assert_eq!(layout.toolbar, 0.0, "minimalism leaves no toolbar row");
    assert!(rect.y > 0.5, "the second pane sits below the first");
    let want_top = layout.card.y + rect.y - BELOW_TOOLBAR;
    let want_right = layout.card.x + rect.right() - RIGHT_INSET;
    assert!(
        (points(dialog.top()) - want_top).abs() < 1.0,
        "minimalism, bottom pane: the dialog at {dialog:?} is not at the pane's top {want_top}"
    );
    assert!(
        (points(dialog.right()) - want_right).abs() < 1.0,
        "minimalism, bottom pane: the dialog at {dialog:?} is not at the pane's right {want_right}"
    );
    assert!(
        points(placed[0].1.top()) < want_top,
        "minimalism: the top pane's dialog stays above the bottom pane's"
    );
}

#[gpui::test]
fn a_sidebar_field_split_hangs_the_dialog_under_the_field_for_every_pane(cx: &mut TestAppContext) {
    let (browser, placed) = bookmark_each_stacked_pane(
        cx,
        SettingsPatch::new().set("addressBar", "sidebar"),
        "address field in the sidebar",
    );
    let field = browser
        .bounds(cx, "arc-address")
        .expect("the sidebar address field");
    for (tab, dialog) in &placed {
        let below = dialog.top() - field.bottom();
        assert!(
            below >= gpui::px(0.)
                && below <= gpui::px(crate::bookmarks_bar::dialog::BELOW_FIELD + 1.),
            "{tab:?}: the dialog at {dialog:?} does not hang under the field at {field:?}"
        );
        assert!(
            (dialog.left() - field.left()).abs() <= gpui::px(4.),
            "{tab:?}: the dialog at {dialog:?} is not lined up with the field at {field:?}"
        );
    }
}

fn point_at(browser: &Browser, cx: &mut TestAppContext, selector: &'static str) {
    let at = browser
        .bounds(cx, selector)
        .unwrap_or_else(|| panic!("{selector} is on screen"))
        .center();
    let mut visual = VisualTestContext::from_window(browser.handle.into(), cx);
    visual.simulate_mouse_move(at, None, gpui::Modifiers::none());
    visual.run_until_parked();
    browser.redraw(cx);
}

fn star_opens_the_dialog_under_the_field(
    browser: &Browser,
    cx: &mut TestAppContext,
    case: &str,
) -> gpui::Bounds<gpui::Pixels> {
    point_at(browser, cx, "arc-address-actions");
    browser.click(cx, "field-bookmark");
    browser.redraw(cx);
    let field = browser
        .bounds(cx, "arc-address")
        .unwrap_or_else(|| panic!("{case}: the field"));
    let dialog = browser
        .bounds(cx, "bookmark-dialog")
        .unwrap_or_else(|| panic!("{case}: the star opened no dialog"));
    let below = dialog.top() - field.bottom();
    assert!(
        below >= gpui::px(0.) && below <= gpui::px(crate::bookmarks_bar::dialog::BELOW_FIELD + 1.),
        "{case}: the dialog at {dialog:?} does not hang under the field at {field:?}"
    );
    assert!(
        (dialog.left() - field.left()).abs() <= gpui::px(4.),
        "{case}: the dialog at {dialog:?} is not lined up with the field at {field:?}"
    );
    dialog
}

#[gpui::test]
fn the_dialog_hangs_under_the_sidebar_field_docked_and_floating(cx: &mut TestAppContext) {
    use crate::sidebar::motion_clock;
    let browser = Browser::open(cx);
    browser.act(
        cx,
        Action::UpdateSettings {
            patch: SettingsPatch::new().set("addressBar", "sidebar"),
            from_sync: false,
        },
    );
    browser.redraw(cx);
    star_opens_the_dialog_under_the_field(&browser, cx, "docked");
    browser.click(cx, "bookmark-dialog-button:Remove");
    assert!(browser.bounds(cx, "bookmark-dialog").is_none());

    browser.keys(cx, "cmd-s");
    browser
        .handle
        .update(cx, |view, _, _| view.dock.snap(0.0))
        .expect("open");
    browser
        .handle
        .update(cx, |view, window, cx| {
            view.handle(crate::msg::Msg::EdgeHover(true), window, cx);
            view.peek.snap(1.0);
        })
        .expect("open");
    browser.redraw(cx);
    assert!(browser.bounds(cx, "peek-sidebar").is_some());
    let opened = star_opens_the_dialog_under_the_field(&browser, cx, "floating");

    motion_clock::step_by_hand();
    point_at(&browser, cx, "bookmark-dialog-button:Done");
    browser
        .handle
        .update(cx, |view, window, cx| {
            view.handle(crate::msg::Msg::EdgeHover(false), window, cx);
        })
        .expect("open");
    let step = std::time::Duration::from_millis(20);
    for _ in 0..25 {
        motion_clock::advance(step);
        cx.executor().advance_clock(step);
        browser.redraw(cx);
        assert_eq!(
            browser.bounds(cx, "bookmark-dialog"),
            Some(opened),
            "the dialog moved while the floating sidebar left"
        );
    }
    let gone = browser.bounds(cx, "peek-sidebar").is_none();
    motion_clock::run_freely();
    assert!(gone, "the floating sidebar never left");
}

#[gpui::test]
fn add_to_sidebar_keeps_subfolders_as_nested_pinned_groups(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    let profile = profile(&browser);
    let store = browser.host.store();
    let top = edits::add_folder_to_bar(store, &profile, "Trip").unwrap();
    edits::add_url(store, &profile, &top, None, "Map", "https://map.example/").unwrap();
    let inner = edits::add_folder(store, &profile, &top, None, "Hotels").unwrap();
    edits::add_url(store, &profile, &inner, None, "Inn", "https://inn.example/").unwrap();
    edits::add_url(
        store,
        &profile,
        &inner,
        None,
        "Lodge",
        "https://lodge.example/",
    )
    .unwrap();
    let host: Arc<dyn UiHost> = browser.host.clone();
    let made = crate::bookmarks_bar::groups::add_folder_groups(
        &host,
        Some(&browser.window),
        &profile,
        std::slice::from_ref(&top),
        false,
    );
    cx.run_until_parked();
    let state = browser.state();
    assert_eq!(made.groups.len(), 1);
    let outer = state.groups.get(&made.groups[0]).unwrap();
    assert_eq!(outer.name, "Trip");
    assert!(outer.pinned);
    assert_eq!(outer.tab_ids.len(), 3);
    let inner = state
        .groups
        .values()
        .find(|g| g.parent_id.as_ref() == Some(&outer.id))
        .expect("Hotels nests inside Trip");
    assert_eq!(inner.name, "Hotels");
    assert!(inner.pinned);
    assert_eq!(inner.tab_ids.len(), 2);
}

#[gpui::test]
fn a_group_sent_to_the_bar_comes_back_with_its_icons_and_color(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    let profile = profile(&browser);
    let a = browser.new_tab(cx, "https://a.example/");
    let b = browser.new_tab(cx, "https://b.example/");
    let named = |name: &str| {
        browser
            .state()
            .groups
            .values()
            .find(|g| g.name == name)
            .map(|g| g.id.clone())
            .expect("the group")
    };
    browser.act(
        cx,
        Action::GroupTabs {
            tabs: vec![a, b.clone()],
            name: "Outer".into(),
            pinned: false,
        },
    );
    let outer = named("Outer");
    browser.act(
        cx,
        Action::GroupTabs {
            tabs: vec![b],
            name: "Nested".into(),
            pinned: false,
        },
    );
    let nested = named("Nested");
    assert_eq!(
        browser
            .state()
            .groups
            .get(&nested)
            .unwrap()
            .parent_id
            .as_ref(),
        Some(&outer)
    );
    for (group, icon, color) in [
        (&outer, "symbol:star.fill", Some(GroupColor::Blue)),
        (&nested, "symbol:book", Some(GroupColor::NoColor)),
    ] {
        browser.act(
            cx,
            Action::UpdateGroup {
                group: group.clone(),
                patch: GroupPatch {
                    icon: Some(Some(icon.into())),
                    color: Some(color),
                    ..GroupPatch::default()
                },
            },
        );
    }
    browser
        .handle
        .update(cx, |view, window, cx| {
            view.group_to_bookmarks_bar(outer.clone(), window, cx)
        })
        .expect("the window is open");
    cx.run_until_parked();
    let converted = browser.state();
    assert!(!converted.groups.contains_key(&outer));
    assert!(!converted.groups.contains_key(&nested));
    let folder = {
        let state = browser.state();
        let tree = state.bookmarks_of(&profile).unwrap();
        tree.children(tree.bar().as_str())
            .iter()
            .find(|id| tree.get(id.as_str()).is_some_and(|n| n.title() == "Outer"))
            .cloned()
            .expect("Outer is on the bar")
    };
    let host: Arc<dyn UiHost> = browser.host.clone();
    crate::bookmarks_bar::add_folder_to_sidebar(&host, &folder, &browser.window, &profile);
    cx.run_until_parked();
    let state = browser.state();
    let restored = |name: &str| {
        state
            .groups
            .values()
            .find(|g| g.name == name)
            .expect("restored")
    };
    let outer = restored("Outer");
    let nested = restored("Nested");
    assert_eq!(nested.parent_id.as_ref(), Some(&outer.id));
    assert_eq!(
        (outer.icon.as_deref(), outer.color),
        (Some("symbol:star.fill"), Some(GroupColor::Blue))
    );
    assert_eq!(
        (nested.icon.as_deref(), nested.color),
        (Some("symbol:book"), Some(GroupColor::NoColor))
    );
}

#[test]
fn export_toasts_reveal_the_written_file() {
    let command = format!(
        "{}{}",
        crate::popovers::toast::REVEAL_ACTION,
        "/tmp/Ardia Bookmarks.html"
    );
    assert_eq!(
        crate::popovers::toast::reveal_target(&command),
        Some("/tmp/Ardia Bookmarks.html")
    );
    assert_eq!(crate::popovers::toast::reveal_target("reveal:"), None);
    assert_eq!(crate::popovers::toast::reveal_target("undoClearTabs"), None);
}

#[gpui::test]
fn new_folder_asks_in_the_window_and_files_the_folder(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    let profile = profile(&browser);
    show_bar(&browser, cx);
    seed(&browser);
    let bar = browser
        .state()
        .bookmarks_of(&profile)
        .map(|tree| tree.bar())
        .unwrap();
    browser
        .handle
        .update(cx, |view, window, cx| {
            let ctx = crate::bookmarks_bar::BarCtx::for_window(
                &view.host,
                &view.emit,
                &view.window_id,
                &view.look.p,
                false,
                cx,
            )
            .unwrap();
            crate::bookmarks_bar::dialog::prompt_new_folder(&ctx, bar.clone(), None, None, cx);
            let _ = window;
        })
        .unwrap();
    browser.redraw(cx);
    assert!(browser.bounds(cx, "bookmark-prompt").is_some());
    browser.typed(cx, "Reading");
    browser.keys(cx, "enter");
    browser.redraw(cx);
    assert!(browser.bounds(cx, "bookmark-prompt").is_none());
    assert!(bar_titles(&browser).contains(&"Reading".to_owned()));
}

#[gpui::test]
fn links_dropped_on_the_bar_become_bookmarks_at_the_spot(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    show_bar(&browser, cx);
    seed(&browser);
    let profile = profile(&browser);
    let bar = browser
        .state()
        .bookmarks_of(&profile)
        .map(|tree| tree.bar())
        .unwrap();
    browser
        .handle
        .update(cx, |view, _, cx| {
            let ctx = crate::bookmarks_bar::BarCtx::for_window(
                &view.host,
                &view.emit,
                &view.window_id,
                &view.look.p,
                false,
                cx,
            )
            .unwrap();
            crate::bookmarks_bar::set_spot(
                &ctx,
                Some(crate::bookmarks_bar::fit::Spot::Slot {
                    parent: bar.clone(),
                    slot: 1,
                }),
                None,
                0,
                cx,
            );
            let items = gpui::ExternalItems {
                paths: Vec::new(),
                urls: vec![
                    "https://dropped.example/a".to_owned(),
                    "javascript:alert(1)".to_owned(),
                ],
                text: Some("Dropped Page".to_owned()),
            };
            crate::bookmarks_bar::drop_links(&ctx, &items, cx);
        })
        .unwrap();
    assert_eq!(
        bar_titles(&browser),
        ["Alpha", "Dropped Page", "Beta", "Work"]
    );
}

#[gpui::test]
fn a_pending_hover_never_reopens_a_submenu_after_the_menu_closes(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    let work = seed(&browser);
    edits::add_folder(
        browser.host.store(),
        &profile(&browser),
        &work,
        None,
        "Deeper",
    )
    .unwrap();
    show_bar(&browser, cx);
    browser.click(cx, "bookmarks-bar-item:Work");
    let deeper = browser
        .bounds(cx, "bookmark-folder-row:Deeper")
        .expect("the subfolder row");
    let mut visual = VisualTestContext::from_window(browser.handle.into(), cx);
    visual.simulate_mouse_move(deeper.center(), None, gpui::Modifiers::none());
    let ui = cx.update(|cx| crate::bookmarks_bar::ui_for(&browser.window, cx));
    cx.update(|cx| ui.update(cx, |ui, _| ui.close_all(true)));
    cx.executor()
        .advance_clock(std::time::Duration::from_millis(
            crate::bookmarks_bar::fit::HOVER_OPEN_MS * 2,
        ));
    cx.run_until_parked();
    assert!(
        cx.update(|cx| ui.read(cx).panels.is_empty()),
        "the hover that started before the close opens nothing"
    );
}

#[gpui::test]
fn moving_down_onto_a_subfolder_row_still_opens_it(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    let work = seed(&browser);
    edits::add_folder(
        browser.host.store(),
        &profile(&browser),
        &work,
        None,
        "Deeper",
    )
    .unwrap();
    show_bar(&browser, cx);
    browser.click(cx, "bookmarks-bar-item:Work");
    let inside = browser
        .bounds(cx, "bookmark-folder-row:Inside")
        .expect("the first row");
    let deeper = browser
        .bounds(cx, "bookmark-folder-row:Deeper")
        .expect("the subfolder row below it");
    assert!(deeper.top() > inside.top());
    let mut visual = VisualTestContext::from_window(browser.handle.into(), cx);
    visual.simulate_mouse_move(inside.center(), None, gpui::Modifiers::none());
    visual.run_until_parked();
    visual.simulate_mouse_move(deeper.center(), None, gpui::Modifiers::none());
    visual.run_until_parked();
    cx.executor()
        .advance_clock(std::time::Duration::from_millis(
            crate::bookmarks_bar::fit::HOVER_OPEN_MS * 2,
        ));
    cx.run_until_parked();
    let ui = cx.update(|cx| crate::bookmarks_bar::ui_for(&browser.window, cx));
    assert!(
        cx.update(|cx| ui.read(cx).panels.iter().any(|panel| panel.level == 1)),
        "the row the pointer moved down to opens its submenu"
    );
}

fn tiles_in(
    browser: &Browser,
    cx: &mut TestAppContext,
    item: gpui::Bounds<gpui::Pixels>,
) -> Vec<gpui::Background> {
    browser
        .handle
        .update(cx, |_, window, _| {
            let scale = window.scale_factor();
            window
                .painted_quads()
                .into_iter()
                .filter(|quad| {
                    let at = gpui::point(
                        gpui::px(quad.bounds.center().x.as_f32() / scale),
                        gpui::px(quad.bounds.center().y.as_f32() / scale),
                    );
                    item.contains(&at)
                })
                .map(|quad| quad.background)
                .collect()
        })
        .expect("the window is open")
}

#[gpui::test]
fn bar_favicons_on_a_light_site_take_the_sites_ink_in_a_dark_window(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    show_bar(&browser, cx);
    browser.act(
        cx,
        Action::UpdateSettings {
            patch: SettingsPatch::new().set("appearance", "dark"),
            from_sync: false,
        },
    );
    let profile = profile(&browser);
    edits::add_url_to_bar(
        browser.host.store(),
        &profile,
        "W59 Lettered",
        "https://w59.example/",
    )
    .unwrap();
    edits::add_url_to_bar(
        browser.host.store(),
        &profile,
        "W59 Index",
        "http://127.0.0.1:8753/",
    )
    .unwrap();
    let active = browser.active();
    browser.act(
        cx,
        Action::UpdatePage {
            tab: active,
            update: ardia_state::actions::PageUpdate {
                theme_color: Some(Some(ardia_theme::RgbaColor::WHITE)),
                ..Default::default()
            },
        },
    );
    browser.redraw(cx);
    assert!(browser.view(cx, |view| view.look().dark));
    let light_tile = gpui::Background::from(crate::primitives::theme_bridge::hsla(
        ardia_theme::tokens::LIGHT.favicon_tile,
    ));
    let dark_tile = gpui::Background::from(crate::primitives::theme_bridge::hsla(
        ardia_theme::tokens::DARK.favicon_tile,
    ));
    let item = browser
        .bounds(cx, "bookmarks-bar-item:W59 Lettered")
        .expect("the bar item");
    let tiles = tiles_in(&browser, cx, item);
    assert!(
        tiles.contains(&light_tile),
        "the letter tile takes the light site's tile"
    );
    assert!(
        !tiles.contains(&dark_tile),
        "the dark window's tile vanishes on a light bar"
    );
    let secondary = crate::primitives::theme_bridge::hsla(
        ardia_theme::tokens::site_toolbar_roles(ardia_theme::RgbaColor::WHITE).secondary,
    );
    let window_palette = browser.view(cx, |view| view.look().p);
    let scoped = crate::bookmarks_bar::site_scoped(
        &window_palette,
        &crate::content::toolbar::ToolbarInk {
            fill: Some(gpui::white()),
            text: gpui::black(),
            secondary,
            icon: gpui::black(),
            icon_disabled: gpui::black(),
            hover: gpui::black(),
            pressed: gpui::black(),
            pill: gpui::black(),
            divider: gpui::black(),
        },
    );
    assert_ne!(window_palette.text_secondary, secondary);
    assert_eq!(
        scoped.text_secondary, secondary,
        "the globe for 127.0.0.1 draws in the site's secondary ink"
    );
    assert!(!scoped.dark);
}

const SOLO: &str = "https://solo.example/";

fn spoken_buttons(browser: &Browser, cx: &mut TestAppContext) -> Vec<String> {
    let window: gpui::AnyWindowHandle = browser.handle.into();
    window
        .update(cx, |_, window, _| window.activate_a11y_for_tests())
        .expect("the window is open");
    browser.redraw(cx);
    let tree = window
        .update(cx, |_, window, _| window.a11y_tree_for_tests())
        .expect("the window is open")
        .expect("an accessibility tree once assistive technology is active");
    tree.nodes
        .iter()
        .filter(|(_, node)| node.role() == gpui::accesskit::Role::Button)
        .map(|(_, node)| node.label().unwrap_or_default().to_owned())
        .collect()
}

fn bar_node(browser: &Browser, url: &str) -> ardia_state::bookmarks::BookmarkNode {
    let state = browser.state();
    let tree = state.bookmarks_of(&profile(browser)).unwrap();
    tree.children(tree.bar().as_str())
        .iter()
        .filter_map(|id| tree.get(id.as_str()))
        .find(|node| {
            matches!(node, ardia_state::bookmarks::BookmarkNode::Url { url: at, .. } if at == url)
        })
        .cloned()
        .unwrap_or_else(|| panic!("{url} is on the bar"))
}

fn assert_favicon_only(browser: &Browser, cx: &mut TestAppContext, url: &'static str) {
    browser.redraw(cx);
    let selector: &'static str = format!("bookmarks-bar-item:{url}").leak();
    let chip = browser
        .bounds(cx, selector)
        .unwrap_or_else(|| panic!("the untitled {url} chip is on the bar"));
    let side = gpui::px(crate::bookmarks_bar::fit::ITEM);
    assert!(
        (chip.size.width - side).abs() <= gpui::px(0.5),
        "the untitled chip is {:?} wide, not a {side:?} square",
        chip.size.width
    );
    assert!(
        spoken_buttons(browser, cx).iter().any(|label| label == url),
        "the untitled chip still tells assistive technology its address"
    );
}

#[gpui::test]
fn an_untitled_bar_bookmark_shows_only_its_favicon(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    let profile = profile(&browser);
    edits::add_url_to_bar(
        browser.host.store(),
        &profile,
        "Alpha",
        "https://alpha.example/",
    )
    .unwrap();
    edits::add_url_to_bar(browser.host.store(), &profile, "  ", SOLO).unwrap();
    show_bar(&browser, cx);
    assert_favicon_only(&browser, cx, SOLO);
    let titled = browser.bounds(cx, "bookmarks-bar-item:Alpha").unwrap();
    assert!(titled.size.width > gpui::px(crate::bookmarks_bar::fit::ITEM));
}

#[gpui::test]
fn an_untitled_bar_folder_keeps_a_readable_name(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    let profile = profile(&browser);
    edits::add_folder_to_bar(browser.host.store(), &profile, "").unwrap();
    show_bar(&browser, cx);
    let folder = browser
        .bounds(cx, "bookmarks-bar-item:Untitled Folder")
        .expect("the untitled folder is named on the bar");
    assert!(folder.size.width > gpui::px(crate::bookmarks_bar::fit::ITEM));
    assert!(
        spoken_buttons(&browser, cx)
            .iter()
            .any(|label| label == ardia_state::bookmarks::UNTITLED_FOLDER)
    );
}

#[gpui::test]
fn clearing_the_name_when_bookmarking_a_page_leaves_a_favicon_only_chip(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    show_bar(&browser, cx);
    browser.new_tab(cx, SOLO);
    browser
        .handle
        .update(cx, |view, window, cx| {
            view.run_command("bookmarkPage", window, cx)
        })
        .unwrap();
    cx.run_until_parked();
    assert!(browser.bounds(cx, "bookmark-dialog").is_some());
    assert!(!bar_node(&browser, SOLO).title().is_empty());
    browser.keys(cx, "cmd-a backspace enter");
    browser.redraw(cx);
    assert!(browser.bounds(cx, "bookmark-dialog").is_none());
    assert_eq!(bar_node(&browser, SOLO).title(), "");
    assert_favicon_only(&browser, cx, SOLO);
}

#[gpui::test]
fn adding_a_bookmark_without_a_name_keeps_it_untitled(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    let profile = profile(&browser);
    edits::add_url_to_bar(
        browser.host.store(),
        &profile,
        "Alpha",
        "https://alpha.example/",
    )
    .unwrap();
    show_bar(&browser, cx);
    browser.new_tab(cx, "ardia://bookmarks");
    browser.click(cx, "bookmarks-organize");
    browser.click(cx, "bookmark-menu:Add Page…");
    assert!(browser.bounds(cx, "bookmark-dialog").is_some());
    browser.click(cx, "bookmark-dialog-field:URL");
    browser.typed(cx, SOLO);
    browser.keys(cx, "enter");
    browser.redraw(cx);
    assert!(browser.bounds(cx, "bookmark-dialog").is_none());
    assert_eq!(bar_node(&browser, SOLO).title(), "");
    assert_favicon_only(&browser, cx, SOLO);
}

#[gpui::test]
fn editing_a_bookmark_to_clear_its_name_persists_and_compacts(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    let profile = profile(&browser);
    edits::add_url_to_bar(browser.host.store(), &profile, "Solo", SOLO).unwrap();
    show_bar(&browser, cx);
    browser.new_tab(cx, "ardia://bookmarks");
    assert!(browser.bounds(cx, "bookmarks-bar-item:Solo").is_some());
    let row = browser.bounds(cx, "bookmark-row:Solo").unwrap();
    let mut visual = VisualTestContext::from_window(browser.handle.into(), cx);
    visual.simulate_event(gpui::MouseDownEvent {
        button: gpui::MouseButton::Right,
        position: row.center(),
        modifiers: gpui::Modifiers::none(),
        click_count: 1,
        first_mouse: false,
    });
    visual.run_until_parked();
    browser.click(cx, "bookmark-menu:Edit…");
    assert!(browser.bounds(cx, "bookmark-dialog").is_some());
    browser.keys(cx, "cmd-a backspace enter");
    browser.redraw(cx);
    assert!(browser.bounds(cx, "bookmark-dialog").is_none());
    assert_eq!(bar_node(&browser, SOLO).title(), "");
    assert!(browser.bounds(cx, "bookmarks-bar-item:Solo").is_none());
    assert_favicon_only(&browser, cx, SOLO);
    assert!(
        browser
            .bounds(cx, "bookmark-row:https://solo.example/")
            .is_some(),
        "the manager still lists the untitled bookmark by its address"
    );
    let root = std::env::temp_dir().join(format!(
        "ardia-untitled-bookmark-{}-{}",
        std::process::id(),
        ardia_state::store::now_ms()
    ));
    let data = ardia_state::persistence::DataDir::new(&root);
    let state = browser.state();
    ardia_state::persistence::documents::save_bookmarks(
        &data,
        state
            .bookmarks
            .iter()
            .map(|(key, tree)| (key, tree.as_ref())),
    )
    .unwrap();
    let loaded = ardia_state::persistence::documents::load_bookmarks(&data, 0);
    let _ = std::fs::remove_dir_all(&root);
    let node = loaded
        .values()
        .find_map(|tree| tree.find_url(SOLO))
        .expect("the saved bookmarks come back");
    assert_eq!(node.title(), "");
}

#[gpui::test]
fn dragging_an_untitled_bookmark_shows_a_square_ghost_with_a_centred_favicon(
    cx: &mut TestAppContext,
) {
    use crate::bookmarks_bar::fit;
    let browser = Browser::open(cx);
    let profile = profile(&browser);
    edits::add_url_to_bar(browser.host.store(), &profile, "", SOLO).unwrap();
    edits::add_url_to_bar(
        browser.host.store(),
        &profile,
        "Alpha",
        "https://alpha.example/",
    )
    .unwrap();
    show_bar(&browser, cx);
    let chip = browser
        .bounds(cx, "bookmarks-bar-item:https://solo.example/")
        .unwrap();
    let from = chip.center();
    let mut visual = VisualTestContext::from_window(browser.handle.into(), cx);
    visual.simulate_mouse_down(from, gpui::MouseButton::Left, gpui::Modifiers::none());
    for step in 1..=6 {
        let at = gpui::point(from.x + gpui::px(6. * step as f32), from.y + gpui::px(20.));
        visual.simulate_mouse_move(at, Some(gpui::MouseButton::Left), gpui::Modifiers::none());
    }
    visual.run_until_parked();
    browser.redraw(cx);
    let ghost = browser
        .bounds(cx, "bookmarks-bar-ghost")
        .expect("the drag shows a ghost");
    let icon = browser
        .bounds(cx, "bookmarks-bar-ghost-icon")
        .expect("the ghost shows the favicon");
    let mut visual = VisualTestContext::from_window(browser.handle.into(), cx);
    visual.simulate_mouse_up(
        gpui::point(from.x + gpui::px(36.), from.y + gpui::px(20.)),
        gpui::MouseButton::Left,
        gpui::Modifiers::none(),
    );
    visual.run_until_parked();
    let near = |a: gpui::Pixels, b: gpui::Pixels| (a - b).abs() <= gpui::px(0.5);
    assert!(
        near(ghost.size.width, gpui::px(fit::ITEM)) && near(ghost.size.height, gpui::px(fit::ITEM)),
        "the ghost {ghost:?} is not a {} pt square",
        fit::ITEM
    );
    assert!(
        near(icon.size.width, gpui::px(fit::FAVICON))
            && near(icon.size.height, gpui::px(fit::FAVICON)),
        "the favicon {icon:?} is not full size"
    );
    assert!(
        near(icon.center().x, ghost.center().x) && near(icon.center().y, ghost.center().y),
        "the favicon {icon:?} is not centred in the ghost {ghost:?}"
    );
}

#[gpui::test]
fn an_untouched_bookmark_dialog_field_keeps_undo_and_redo_off_tab_history(cx: &mut TestAppContext) {
    use crate::primitives::text_input::{Redo, Undo};
    let browser = Browser::open(cx);
    browser.act(
        cx,
        Action::UpdateSettings {
            patch: SettingsPatch::new().set("undoReopensClosedTab", true),
            from_sync: false,
        },
    );
    show_bar(&browser, cx);
    seed(&browser);
    browser.new_tab(cx, "https://one.example/");
    browser.new_tab(cx, "https://two.example/");
    browser
        .handle
        .update(cx, |view, window, cx| {
            let ctx = crate::bookmarks_bar::BarCtx::for_window(
                &view.host,
                &view.emit,
                &view.window_id,
                &view.look.p,
                false,
                cx,
            )
            .unwrap();
            crate::bookmarks_bar::bookmark_all_tabs(&ctx, window, cx);
        })
        .unwrap();
    browser.redraw(cx);
    assert!(browser.bounds(cx, "bookmark-dialog").is_some());
    let passed = std::rc::Rc::new(std::cell::Cell::new(0));
    cx.update(|cx| {
        let undos = passed.clone();
        cx.on_action(move |_: &Undo, _| undos.set(undos.get() + 1));
        let redos = passed.clone();
        cx.on_action(move |_: &Redo, _| redos.set(redos.get() + 1));
    });
    browser.host.take_calls();
    browser.keys(cx, "cmd-z cmd-shift-z");
    assert_eq!(passed.get(), 0, "the field kept both keys");
    assert!(
        !browser.host.take_calls().iter().any(|call| matches!(
            call,
            crate::mock::HostCall::AppCommand { command, .. }
                if command == "std:undo:" || command == "std:redo:"
        )),
        "nothing reached tab history"
    );
    assert!(browser.bounds(cx, "bookmark-dialog").is_some());
}

fn bar_and_card(
    browser: &Browser,
    cx: &mut TestAppContext,
) -> (gpui::Bounds<gpui::Pixels>, gpui::Bounds<gpui::Pixels>) {
    (
        browser.bounds(cx, "bookmarks-bar").expect("the bar"),
        browser.bounds(cx, "content-card").expect("the card"),
    )
}

fn float_the_sidebar(
    browser: &Browser,
    cx: &mut TestAppContext,
    side: &str,
) -> gpui::Bounds<gpui::Pixels> {
    put_sidebar_on(browser, cx, side);
    hide_sidebar(browser, cx);
    let (bar, card) = bar_and_card(browser, cx);
    assert_eq!(
        (bar.left(), bar.right()),
        (card.left(), card.right()),
        "with no sidebar out the bar spans the card"
    );
    peek_out(browser, cx);
    let peek = browser
        .bounds(cx, "peek-sidebar")
        .expect("the floating sidebar");
    assert!(
        peek.left() < card.right() && peek.right() > card.left(),
        "the floating sidebar {peek:?} lies over the card {card:?}"
    );
    peek
}

fn measured(
    browser: &Browser,
    cx: &mut TestAppContext,
    key: &str,
) -> crate::bookmarks_bar::fit::Rect {
    cx.update(|cx| {
        crate::bookmarks_bar::ui_for(&browser.window, cx)
            .read(cx)
            .rect(key)
    })
    .unwrap_or_else(|| panic!("the bar measured {key}"))
}

#[gpui::test]
fn the_bar_spans_the_card_beside_a_docked_sidebar(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    seed(&browser);
    show_bar(&browser, cx);
    for side in ["left", "right"] {
        put_sidebar_on(&browser, cx, side);
        browser.redraw(cx);
        assert!(browser.bounds(cx, "sidebar").is_some());
        let (bar, card) = bar_and_card(&browser, cx);
        assert_eq!(
            (bar.left(), bar.right()),
            (card.left(), card.right()),
            "the bar spans the card beside a sidebar docked on the {side}"
        );
    }
}

#[gpui::test]
fn the_bar_starts_clear_of_a_leading_floating_sidebar(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    seed(&browser);
    show_bar(&browser, cx);
    let peek = float_the_sidebar(&browser, cx, "left");
    let (bar, card) = bar_and_card(&browser, cx);
    assert!(
        bar.left() >= peek.right(),
        "the bar {bar:?} starts under the floating sidebar {peek:?}"
    );
    assert_eq!(bar.right(), card.right());
    let alpha = browser.bounds(cx, "bookmarks-bar-item:Alpha").unwrap();
    assert!(alpha.left() >= peek.right());
    let whole = measured(&browser, cx, "bar");
    assert_eq!(
        (whole.x, whole.w),
        (f32::from(bar.left()), f32::from(bar.size.width)),
        "the bar measures itself where it draws"
    );
    opens_work_under_its_chip(&browser, cx, peek);
    browser.keys(cx, "escape");
    let tab = browser.active();
    browser.click(cx, "bookmarks-bar-item:Alpha");
    assert_eq!(
        browser.state().tab(tab.as_str()).unwrap().url,
        "https://alpha.example/"
    );
}

#[gpui::test]
fn the_bar_ends_clear_of_a_trailing_floating_sidebar(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    seed(&browser);
    show_bar(&browser, cx);
    let peek = float_the_sidebar(&browser, cx, "right");
    let (bar, card) = bar_and_card(&browser, cx);
    assert!(
        bar.right() <= peek.left(),
        "the bar {bar:?} ends under the floating sidebar {peek:?}"
    );
    assert_eq!(bar.left(), card.left());
    let other = measured(&browser, cx, "other");
    assert!(
        other.x >= f32::from(bar.left()) && other.x + other.w <= f32::from(peek.left()),
        "Other Bookmarks {other:?} sits under the floating sidebar {peek:?}"
    );
    opens_work_under_its_chip(&browser, cx, peek);
}

fn opens_work_under_its_chip(
    browser: &Browser,
    cx: &mut TestAppContext,
    peek: gpui::Bounds<gpui::Pixels>,
) {
    let work = browser.bounds(cx, "bookmarks-bar-item:Work").unwrap();
    browser.click(cx, "bookmarks-bar-item:Work");
    let menu = browser
        .bounds(cx, "bookmark-folder-menu:0")
        .expect("the folder menu");
    assert!(
        menu.top() >= work.bottom() && menu.left() <= work.left() && menu.right() >= work.left(),
        "the folder menu {menu:?} opens under its chip {work:?}"
    );
    assert!(
        menu.right() <= peek.left() || menu.left() >= peek.right(),
        "the folder menu {menu:?} opens under the floating sidebar {peek:?}"
    );
}

fn zero_page_frame(browser: &Browser, cx: &mut TestAppContext, setting: &str) {
    let patch = match setting {
        "pageFrame" => SettingsPatch::new().set("pageFrame", 0u8),
        _ => SettingsPatch::new().set(setting, true),
    };
    browser.act(
        cx,
        Action::UpdateSettings {
            patch,
            from_sync: false,
        },
    );
}

#[gpui::test]
fn the_bar_keeps_clear_of_a_floating_sidebar_with_no_page_frame(cx: &mut TestAppContext) {
    for setting in ["pageFrame", "minimalismMode"] {
        for side in ["left", "right"] {
            let browser = Browser::open(cx);
            seed(&browser);
            show_bar(&browser, cx);
            zero_page_frame(&browser, cx, setting);
            let peek = float_the_sidebar(&browser, cx, side);
            let (bar, card) = bar_and_card(&browser, cx);
            let at = format!("{setting} with the sidebar on the {side}");
            if side == "left" {
                assert!(
                    card.left() < peek.left(),
                    "{at}: the card {card:?} meets the window beyond {peek:?}"
                );
                assert!(
                    bar.left() >= peek.right() && bar.right() == card.right(),
                    "{at}: the bar {bar:?} starts under the floating sidebar {peek:?}"
                );
            } else {
                assert!(
                    card.right() > peek.right(),
                    "{at}: the card {card:?} meets the window beyond {peek:?}"
                );
                assert!(
                    bar.right() <= peek.left() && bar.left() == card.left(),
                    "{at}: the bar {bar:?} ends under the floating sidebar {peek:?}"
                );
            }
        }
    }
}

pub(super) fn unclipped_past(
    browser: &Browser,
    cx: &mut TestAppContext,
    row: gpui::Bounds<gpui::Pixels>,
    edge: gpui::Pixels,
) -> Vec<[f32; 2]> {
    let (row_left, row_right) = (f32::from(row.left()), f32::from(row.right()));
    let (top, bottom, edge) = (
        f32::from(row.top()),
        f32::from(row.bottom()),
        f32::from(edge),
    );
    browser
        .handle
        .update(cx, |_, window, _| {
            let scale = window.scale_factor();
            let scene = window.rendered_scene();
            let past = |bounds: gpui::Bounds<gpui::ScaledPixels>,
                        mask: &gpui::ContentMask<gpui::ScaledPixels>| {
                let at = |v: gpui::ScaledPixels| v.as_f32() / scale;
                let seen = bounds.intersect(&mask.bounds);
                let (left, right) = (at(bounds.origin.x), at(bounds.origin.x + bounds.size.width));
                let middle = at(bounds.origin.y + bounds.size.height / 2.0);
                let clip = at(mask.bounds.origin.x + mask.bounds.size.width);
                let whole_row = left <= row_left + 0.5 && right >= row_right - 0.5;
                (seen.size.width.as_f32() > 0.0
                    && !whole_row
                    && left < edge
                    && clip > edge + 0.5
                    && middle >= top
                    && middle <= bottom)
                    .then_some([left, clip])
            };
            scene
                .quads
                .iter()
                .filter_map(|q| past(q.bounds, &q.content_mask))
                .chain(
                    scene
                        .monochrome_sprites
                        .iter()
                        .filter_map(|s| past(s.bounds, &s.content_mask)),
                )
                .chain(
                    scene
                        .polychrome_sprites
                        .iter()
                        .filter_map(|s| past(s.bounds, &s.content_mask)),
                )
                .collect()
        })
        .expect("the window is open")
}

#[gpui::test]
fn a_narrow_bar_beside_a_floating_sidebar_draws_nothing_under_it(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    seed(&browser);
    show_bar(&browser, cx);
    let peek = float_the_sidebar(&browser, cx, "right");
    let card = browser.bounds(cx, "content-card").expect("the card");
    let other = measured(&browser, cx, "other");
    let narrow = f32::from(peek.size.width) + other.w / 2.0;
    gpui::VisualTestContext::from_window(browser.handle.into(), cx).simulate_resize(gpui::size(
        card.left() * 2.0 + gpui::px(narrow),
        gpui::px(600.),
    ));
    browser.redraw(cx);
    let peek = browser
        .bounds(cx, "peek-sidebar")
        .expect("the floating sidebar");
    let (bar, card) = bar_and_card(&browser, cx);
    assert!(
        bar.left() == card.left() && bar.right() <= peek.left(),
        "the bar {bar:?} ends under the floating sidebar {peek:?}"
    );
    let bar = gpui::Bounds::new(
        gpui::point(card.left(), bar.top()),
        gpui::size(card.size.width, bar.size.height),
    );
    let other = measured(&browser, cx, "other");
    assert!(
        other.x + other.w > f32::from(peek.left()),
        "Other Bookmarks {other:?} overruns the narrow bar {bar:?}"
    );
    let spills = unclipped_past(&browser, cx, bar, peek.left());
    assert!(
        spills.is_empty(),
        "the bar can draw under the floating sidebar {peek:?}: {spills:?}"
    );
    gpui::VisualTestContext::from_window(browser.handle.into(), cx).simulate_resize(gpui::size(
        card.left() * 2.0 + peek.size.width,
        gpui::px(600.),
    ));
    browser.redraw(cx);
    let left_over: Vec<String> = cx.update(|cx| {
        crate::bookmarks_bar::ui_for(&browser.window, cx)
            .read(cx)
            .bounds
            .keys()
            .filter(|k| *k == "bar" || *k == "other" || k.starts_with("bar:"))
            .cloned()
            .collect()
    });
    assert!(
        left_over.is_empty(),
        "a zero-width bar kept stale measurements: {left_over:?}"
    );
    assert!(
        browser.bounds(cx, "bookmarks-bar").is_none(),
        "a zero-width bar should not mount interactive chips"
    );
}

fn colour_the_site(browser: &Browser, cx: &mut TestAppContext) -> gpui::Background {
    let colour = ardia_theme::RgbaColor::WHITE;
    browser.act(
        cx,
        Action::UpdatePage {
            tab: browser.active(),
            update: ardia_state::actions::PageUpdate {
                theme_color: Some(Some(colour)),
                ..Default::default()
            },
        },
    );
    gpui::Background::from(
        crate::content::toolbar::site_ink(colour)
            .fill
            .expect("a site fill"),
    )
}

fn site_fills(browser: &Browser, cx: &mut TestAppContext, fill: gpui::Background) -> Vec<[f32; 4]> {
    browser
        .handle
        .update(cx, |_, window, _| {
            let scale = window.scale_factor();
            window
                .painted_quads()
                .into_iter()
                .filter(|quad| quad.background == fill)
                .map(|quad| {
                    [
                        quad.bounds.origin.x.as_f32() / scale,
                        quad.bounds.origin.y.as_f32() / scale,
                        quad.bounds.size.width.as_f32() / scale,
                        quad.bounds.size.height.as_f32() / scale,
                    ]
                })
                .collect()
        })
        .expect("the window is open")
}

#[gpui::test]
fn a_site_coloured_bar_keeps_its_fill_across_the_card_under_a_floating_sidebar(
    cx: &mut TestAppContext,
) {
    let browser = Browser::open(cx);
    seed(&browser);
    show_bar(&browser, cx);
    let fill = colour_the_site(&browser, cx);
    let peek = float_the_sidebar(&browser, cx, "left");
    let (bar, card) = bar_and_card(&browser, cx);
    assert!(bar.left() >= peek.right());
    let row = [
        f32::from(card.left()),
        f32::from(bar.top()),
        f32::from(card.size.width),
        f32::from(bar.size.height),
    ];
    let fills = site_fills(&browser, cx, fill);
    assert!(
        fills.contains(&row),
        "no site fill covers the bar's whole row {row:?}: {fills:?}"
    );
}

#[gpui::test]
fn a_site_coloured_window_with_no_bookmarks_paints_no_bar_row(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    show_bar(&browser, cx);
    assert!(
        browser.state().bookmarks_of(&profile(&browser)).is_none(),
        "the profile has no bookmarks yet"
    );
    let fill = colour_the_site(&browser, cx);
    browser.redraw(cx);
    let fills = site_fills(&browser, cx, fill);
    assert!(
        fills.is_empty(),
        "a bar with no bookmarks paints its row: {fills:?}"
    );
}

#[gpui::test]
fn a_bar_squeezed_by_a_floating_sidebar_overflows_and_keeps_other_bookmarks(
    cx: &mut TestAppContext,
) {
    let browser = Browser::open(cx);
    seed(&browser);
    let profile = profile(&browser);
    for index in 0..40 {
        edits::add_url_to_bar(
            browser.host.store(),
            &profile,
            &format!("Bookmark number {index}"),
            &format!("https://many.example/{index}"),
        )
        .unwrap();
    }
    show_bar(&browser, cx);
    let peek = float_the_sidebar(&browser, cx, "right");
    let overflow = measured(&browser, cx, "overflow");
    let other = measured(&browser, cx, "other");
    assert!(
        overflow.x + overflow.w <= other.x && other.x + other.w <= f32::from(peek.left()),
        "the overflow chevron {overflow:?} and Other Bookmarks {other:?} stay left of {peek:?}"
    );
    let shown: Vec<gpui::Bounds<gpui::Pixels>> = (0..40)
        .filter_map(|index| {
            let selector: &'static str =
                Box::leak(format!("bookmarks-bar-item:Bookmark number {index}").into_boxed_str());
            browser.bounds(cx, selector)
        })
        .collect();
    assert!(
        !shown.is_empty() && shown.len() < 40,
        "some chips show and the rest wait behind the chevron: {}",
        shown.len()
    );
    for chip in shown {
        assert!(
            f32::from(chip.right()) <= overflow.x,
            "the chip {chip:?} runs past the overflow chevron {overflow:?}"
        );
    }
    let tree = browser
        .state()
        .bookmarks_of(&profile)
        .cloned()
        .expect("a tree");
    let stale: Vec<crate::bookmarks_bar::fit::Rect> = cx.update(|cx| {
        let ui = crate::bookmarks_bar::ui_for(&browser.window, cx).read(cx);
        tree.children(tree.bar().as_str())
            .iter()
            .filter_map(|id| ui.rect(&format!("bar:{id}")))
            .filter(|rect| rect.x + rect.w > overflow.x)
            .collect()
    });
    assert!(
        stale.is_empty(),
        "chips behind the chevron keep where they last drew: {stale:?}"
    );
}

#[gpui::test]
fn dragging_on_the_bar_reorders_beside_a_floating_sidebar(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    seed(&browser);
    show_bar(&browser, cx);
    float_the_sidebar(&browser, cx, "left");
    drag_alpha_past_work(&browser, cx);
}

#[gpui::test]
fn the_first_bookmark_takes_a_click_while_an_empty_window_holds_the_sidebar_out(
    cx: &mut TestAppContext,
) {
    let browser = Browser::open(cx);
    seed(&browser);
    show_bar(&browser, cx);
    hide_sidebar(&browser, cx);
    let blank = browser
        .host
        .store()
        .dispatch(Action::NewTab {
            window: browser.window.clone(),
            tab: ardia_state::NewTab::default(),
        })
        .expect("a new tab")
        .tab
        .expect("a tab id");
    let others: Vec<_> = browser
        .state()
        .view_tabs(browser.window.as_str(), None)
        .iter()
        .filter(|tab| tab.id != blank)
        .map(|tab| tab.id.clone())
        .collect();
    browser.act(
        cx,
        Action::CloseTabs {
            tabs: others,
            last_closes_window: false,
        },
    );
    browser.redraw(cx);
    cx.executor()
        .advance_clock(std::time::Duration::from_millis(400));
    cx.run_until_parked();
    browser
        .handle
        .update(cx, |view, _, _| view.peek.snap(1.0))
        .expect("open");
    browser.redraw(cx);
    assert_eq!(browser.active(), blank);
    assert!(
        browser.view(cx, |view| view.sidebar_edge.empty.shown),
        "the empty window holds the sidebar out"
    );
    let peek = browser
        .bounds(cx, "peek-sidebar")
        .expect("the floating sidebar");
    let (bar, card) = bar_and_card(&browser, cx);
    assert!(
        peek.right() > card.left(),
        "the floating sidebar {peek:?} lies over the card {card:?}"
    );
    assert!(
        bar.left() >= peek.right(),
        "the bar {bar:?} starts under the floating sidebar {peek:?}"
    );
    browser.click(cx, "bookmarks-bar-item:Alpha");
    assert_eq!(
        browser.state().tab(blank.as_str()).unwrap().url,
        "https://alpha.example/"
    );
}
