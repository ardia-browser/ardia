use gpui::TestAppContext;
use state::BookmarkId;
use state::bookmarks::BookmarkNode;

use super::support::{Browser, active_profile as profile, bar_titles};
use crate::UiHost;
use crate::pages::bookmarks::edits;

fn seed(browser: &Browser) -> (BookmarkId, Vec<BookmarkId>) {
    let profile = profile(browser);
    let store = browser.host.store();
    let mut made = Vec::new();
    for name in ["Alpha", "Beta", "Gamma"] {
        made.push(
            edits::add_url_to_bar(
                store,
                &profile,
                name,
                &format!("https://{}.example/", name.to_lowercase()),
            )
            .unwrap(),
        );
    }
    let folder = edits::add_folder_to_bar(store, &profile, "Work").unwrap();
    (folder, made)
}

fn click(browser: &Browser, cx: &mut TestAppContext, selector: &'static str) {
    browser.click(cx, selector);
}

#[gpui::test]
fn the_bookmarks_page_lists_the_bar_beside_the_folder_tree(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    seed(&browser);
    browser.new_tab(cx, "ardia://bookmarks");
    assert!(browser.bounds(cx, "bookmarks-page").is_some());
    let tree = browser.drawn(cx, "bookmarks-tree");
    let list = browser.drawn(cx, "bookmarks-list");
    assert!(tree.right() <= list.left(), "the tree sits beside the list");
    assert!(browser.bounds(cx, "bookmark-row:Alpha").is_some());
    assert!(browser.bounds(cx, "bookmark-row:Work").is_some());
}

#[gpui::test]
fn more_actions_has_matching_outer_insets(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    seed(&browser);
    browser.new_tab(cx, "ardia://bookmarks");
    browser.click(cx, "bookmark-row:Alpha");
    let row = browser.drawn(cx, "bookmark-row:Alpha");
    let button = browser.drawn(cx, "bookmark-more-0");
    let inset = button.top() - row.top();
    assert_eq!(row.bottom() - button.bottom(), inset);
    assert_eq!(row.right() - button.right(), inset);
}

#[gpui::test]
fn selection_actions_stay_in_the_header_when_the_page_narrows(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    seed(&browser);
    browser.new_tab(cx, "ardia://bookmarks");
    browser.click(cx, "bookmark-row:Alpha");
    for width in [785., 675., 1180.] {
        browser
            .visual(cx)
            .simulate_resize(gpui::size(gpui::px(width), gpui::px(650.)));
        browser.redraw(cx);
        let page = browser.drawn(cx, "bookmarks-page");
        let list = browser.drawn(cx, "bookmarks-list");
        let search = browser.drawn(cx, "page-search");
        let cancel = browser.drawn(cx, "bookmarks-cancel-selection");
        let delete = browser.drawn(cx, "bookmarks-delete");
        assert!(cancel.right() <= delete.left());
        assert!(delete.right() <= page.right() && delete.bottom() <= list.top());
        assert!(search.right() <= cancel.left() || search.bottom() <= cancel.top());
        if width >= 785. {
            assert!(search.top() < delete.bottom() && delete.top() < search.bottom());
        }
    }
    browser.click(cx, "bookmarks-cancel-selection");
    assert!(browser.bounds(cx, "bookmarks-delete").is_none());
}

#[gpui::test]
fn cancel_clears_the_bookmark_range_before_the_next_shift_click(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    seed(&browser);
    browser.new_tab(cx, "ardia://bookmarks");
    browser.click(cx, "bookmark-row:Alpha");
    browser.click_with(cx, "bookmark-row:Beta", gpui::Modifiers::shift());
    browser.click(cx, "bookmarks-cancel-selection");
    assert!(browser.bounds(cx, "bookmarks-delete").is_none());
    assert!(browser.bounds(cx, "bookmarks-organize").is_some());
    browser.click_with(cx, "bookmark-row:Gamma", gpui::Modifiers::shift());
    browser.click(cx, "bookmarks-delete");
    assert_eq!(bar_titles(&browser), ["Alpha", "Beta", "Work"]);
    browser.click(cx, "bookmarks-undo-action");
    assert_eq!(bar_titles(&browser), ["Alpha", "Beta", "Gamma", "Work"]);
}

#[gpui::test]
fn deleting_a_row_offers_undo(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    seed(&browser);
    browser.new_tab(cx, "ardia://bookmarks");
    click(&browser, cx, "bookmark-row:Alpha");
    browser.keys(cx, "backspace");
    assert_eq!(bar_titles(&browser), ["Beta", "Gamma", "Work"]);
    assert!(browser.bounds(cx, "bookmarks-undo").is_some());
    super::toast_frames::assert_message(
        &browser,
        cx,
        "1 item deleted",
        gpui::accesskit::Role::Status,
        gpui::accesskit::Live::Polite,
    );
    browser.click(cx, "bookmarks-undo-action");
    assert_eq!(bar_titles(&browser), ["Alpha", "Beta", "Gamma", "Work"]);
}

#[gpui::test]
fn the_organize_menu_makes_a_new_folder(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    seed(&browser);
    browser.new_tab(cx, "ardia://bookmarks");
    click(&browser, cx, "bookmarks-organize");
    assert!(browser.bounds(cx, "bookmark-menu").is_some());
    click(&browser, cx, "bookmark-menu:New Folder…");
    assert!(browser.bounds(cx, "bookmark-dialog").is_some());
    assert!(browser.bounds(cx, "bookmark-folder-picker").is_some());
    browser.typed(cx, "Reading");
    browser.keys(cx, "enter");
    assert!(browser.bounds(cx, "bookmark-dialog").is_none());
    assert!(bar_titles(&browser).contains(&"Reading".to_owned()));
    let state = browser.state();
    let tree = state.bookmarks_of(&profile(&browser)).unwrap();
    let made =
        tree.children(tree.bar().as_str())
            .iter()
            .find_map(|id| match tree.get(id.as_str()) {
                Some(BookmarkNode::Folder { title, .. }) if title == "Reading" => Some(id.clone()),
                _ => None,
            });
    assert!(made.is_some());
}

#[gpui::test]
fn row_menus_edit_bookmarks(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    seed(&browser);
    browser.new_tab(cx, "ardia://bookmarks");
    let row = browser.bounds(cx, "bookmark-row:Alpha").unwrap();
    let mut visual = browser.visual(cx);
    visual.simulate_event(gpui::MouseDownEvent {
        button: gpui::MouseButton::Right,
        position: row.center(),
        modifiers: gpui::Modifiers::none(),
        click_count: 1,
        first_mouse: false,
    });
    visual.run_until_parked();
    assert!(
        browser
            .bounds(cx, "bookmark-menu:Open in New Tab")
            .is_some()
    );
    assert!(browser.bounds(cx, "bookmark-menu:Edit…").is_some());
    click(&browser, cx, "bookmark-menu:Edit…");
    assert!(browser.bounds(cx, "bookmark-dialog").is_some());
    browser.keys(cx, "cmd-a");
    browser.typed(cx, "Renamed");
    browser.keys(cx, "enter");
    assert_eq!(bar_titles(&browser)[0], "Renamed");
}

fn drag(
    browser: &Browser,
    cx: &mut TestAppContext,
    from: gpui::Point<gpui::Pixels>,
    to: gpui::Point<gpui::Pixels>,
) {
    let mut visual = browser.visual(cx);
    visual.simulate_mouse_down(from, gpui::MouseButton::Left, gpui::Modifiers::none());
    for step in 1..=6 {
        let t = step as f32 / 6.0;
        let at = gpui::point(from.x + (to.x - from.x) * t, from.y + (to.y - from.y) * t);
        visual.simulate_mouse_move(at, Some(gpui::MouseButton::Left), gpui::Modifiers::none());
    }
    visual.simulate_mouse_up(to, gpui::MouseButton::Left, gpui::Modifiers::none());
    visual.run_until_parked();
}

#[gpui::test]
fn dragging_moves_rows_into_folders_and_between_rows(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    let (folder, _) = seed(&browser);
    browser.new_tab(cx, "ardia://bookmarks");
    let alpha = browser.bounds(cx, "bookmark-row:Alpha").unwrap();
    let work = browser.bounds(cx, "bookmark-row:Work").unwrap();
    drag(&browser, cx, alpha.center(), work.center());
    assert_eq!(bar_titles(&browser), ["Beta", "Gamma", "Work"]);
    let state = browser.state();
    let tree = state.bookmarks_of(&profile(&browser)).unwrap();
    assert_eq!(tree.children(folder.as_str()).len(), 1);
    let gamma = browser.bounds(cx, "bookmark-row:Gamma").unwrap();
    let beta = browser.bounds(cx, "bookmark-row:Beta").unwrap();
    drag(
        &browser,
        cx,
        gamma.center(),
        gpui::point(beta.center().x, beta.top() + gpui::px(4.)),
    );
    assert_eq!(bar_titles(&browser), ["Gamma", "Beta", "Work"]);
    let gamma = browser.bounds(cx, "bookmark-row:Gamma").unwrap();
    let beta = browser.bounds(cx, "bookmark-row:Beta").unwrap();
    let work = browser.bounds(cx, "bookmark-row:Work").unwrap();
    let mut visual = browser.visual(cx);
    visual.simulate_mouse_down(
        beta.center(),
        gpui::MouseButton::Left,
        gpui::Modifiers::none(),
    );
    for at in [
        beta.center() + gpui::point(gpui::px(0.), gpui::px(8.)),
        work.center(),
    ] {
        visual.simulate_mouse_move(at, Some(gpui::MouseButton::Left), gpui::Modifiers::none());
    }
    visual.simulate_mouse_up(
        gpui::point(gamma.center().x, gamma.top() + gpui::px(4.)),
        gpui::MouseButton::Left,
        gpui::Modifiers::none(),
    );
    visual.run_until_parked();
    assert_eq!(
        bar_titles(&browser),
        ["Beta", "Gamma", "Work"],
        "a release lands on the row under the pointer, not the last move's aim"
    );
}

#[gpui::test]
fn the_open_folder_is_marked_like_a_selected_row_not_with_the_accent(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    seed(&browser);
    browser.new_tab(cx, "ardia://bookmarks");
    browser.redraw(cx);
    let bounds = browser
        .bounds(cx, "bookmarks-folder:Bookmarks Bar")
        .expect("the open folder's row");
    let visual = gpui::VisualTestContext::from_window(browser.handle.into(), cx);
    visual.run_until_parked();
    let (quads, scale) = browser
        .handle
        .update(cx, |_, window, _| {
            (window.painted_quads(), window.scale_factor())
        })
        .expect("open");
    let near = |a: gpui::ScaledPixels, b: gpui::Pixels| (a.0 / scale - f32::from(b)).abs() < 0.75;
    let shown = quads
        .iter()
        .filter(|quad| {
            near(quad.bounds.origin.x, bounds.origin.x)
                && near(quad.bounds.origin.y, bounds.origin.y)
                && near(quad.bounds.size.width, bounds.size.width)
                && near(quad.bounds.size.height, bounds.size.height)
        })
        .find_map(|quad| quad.background.as_solid().filter(|fill| fill.a > 0.001))
        .expect("the open folder paints a fill");
    let (selected, accent) = browser.view(cx, |view| {
        (view.look().p.row_selected, view.look().p.form_accent)
    });
    assert_eq!(shown, selected);
    assert_ne!(shown, accent);
}

#[gpui::test]
fn the_row_last_picked_is_the_one_a_screen_reader_is_on(cx: &mut TestAppContext) {
    use super::support::a11y_focus;
    use gpui::accesskit::Role;
    let browser = Browser::open(cx);
    seed(&browser);
    browser.new_tab(cx, "ardia://bookmarks");
    click(&browser, cx, "bookmark-row:Alpha");
    let option = |title: &str| (Role::ListBoxOption, title.to_owned());
    assert_eq!(a11y_focus(&browser, cx), option("Alpha"));
    browser.click_with(
        cx,
        "bookmark-row:Gamma",
        gpui::Modifiers {
            shift: true,
            ..Default::default()
        },
    );
    assert_eq!(a11y_focus(&browser, cx), option("Gamma"));
    click(&browser, cx, "bookmarks-cancel-selection");
    assert_ne!(a11y_focus(&browser, cx).0, Role::ListBoxOption);
}

#[gpui::test]
fn select_all_moves_a_screen_reader_off_a_row_that_was_dragged_away(cx: &mut TestAppContext) {
    use super::support::a11y_focus;
    use gpui::accesskit::Role;
    let browser = Browser::open(cx);
    seed(&browser);
    browser.new_tab(cx, "ardia://bookmarks");
    click(&browser, cx, "bookmark-row:Alpha");
    let alpha = browser.drawn(cx, "bookmark-row:Alpha");
    let work = browser.drawn(cx, "bookmark-row:Work");
    drag(&browser, cx, alpha.center(), work.center());
    assert_eq!(bar_titles(&browser), ["Beta", "Gamma", "Work"]);
    browser.keys(cx, "cmd-a");
    let option = |title: &str| (Role::ListBoxOption, title.to_owned());
    assert_eq!(a11y_focus(&browser, cx), option("Beta"));
}

#[gpui::test]
fn a_picked_row_scrolled_far_away_offers_no_unseen_button(cx: &mut TestAppContext) {
    use super::support::a11y_focus;
    use gpui::accesskit::Role;
    let browser = Browser::open(cx);
    let profile = profile(&browser);
    for n in 0..200 {
        let (name, url) = (format!("Page {n}"), format!("https://page-{n}.example/"));
        edits::add_url_to_bar(browser.host.store(), &profile, &name, &url).unwrap();
    }
    browser.new_tab(cx, "ardia://bookmarks");
    click(&browser, cx, "bookmark-row:Page 0");
    let picked = (Role::ListBoxOption, "Page 0".to_owned());
    let buttons_reached = |cx: &mut TestAppContext, back: bool| {
        let mut reached = 0;
        for _ in 0..80 {
            browser.update(cx, |_, window, cx| {
                if back {
                    window.focus_prev(cx);
                } else {
                    window.focus_next(cx);
                }
            });
            reached += usize::from(a11y_focus(&browser, cx).1 == "More actions");
        }
        reached
    };
    assert_eq!(a11y_focus(&browser, cx), picked);
    assert_ne!(buttons_reached(cx, false), 0);
    assert_ne!(buttons_reached(cx, true), 0);
    click(&browser, cx, "bookmark-row:Page 0");
    let list = browser.drawn(cx, "bookmarks-list");
    browser.visual(cx).simulate_event(gpui::ScrollEvent {
        position: list.center(),
        delta: gpui::ScrollDelta::Pixels(gpui::point(gpui::px(0.), gpui::px(-4000.))),
        ..Default::default()
    });
    browser.visual(cx).simulate_mouse_move(
        gpui::point(gpui::px(1.), gpui::px(1.)),
        None,
        gpui::Modifiers::default(),
    );
    assert_eq!(a11y_focus(&browser, cx), picked);
    assert_eq!(buttons_reached(cx, false), 0);
    assert_eq!(buttons_reached(cx, true), 0);
}

fn double_click(browser: &Browser, cx: &mut TestAppContext, selector: &'static str) {
    let at = browser.drawn(cx, selector).center();
    let mut visual = browser.visual(cx);
    for click_count in [1, 2] {
        visual.simulate_event(gpui::MouseDownEvent {
            button: gpui::MouseButton::Left,
            position: at,
            modifiers: gpui::Modifiers::none(),
            click_count,
            first_mouse: false,
        });
        visual.simulate_event(gpui::MouseUpEvent {
            button: gpui::MouseButton::Left,
            position: at,
            modifiers: gpui::Modifiers::none(),
            click_count,
        });
    }
    visual.run_until_parked();
    browser.redraw(cx);
}

fn click_point(browser: &Browser, cx: &mut TestAppContext, at: gpui::Point<gpui::Pixels>) {
    let mut visual = browser.visual(cx);
    visual.simulate_click(at, gpui::Modifiers::none());
    visual.run_until_parked();
    browser.redraw(cx);
}

fn seed_nested(browser: &Browser) -> (BookmarkId, BookmarkId, BookmarkId) {
    let profile = profile(browser);
    let store = browser.host.store();
    edits::add_url_to_bar(store, &profile, "Alpha", "https://alpha.example/").unwrap();
    let work = edits::add_folder_to_bar(store, &profile, "Work").unwrap();
    let projects = edits::add_folder(store, &profile, &work, None, "Projects").unwrap();
    edits::add_url(
        store,
        &profile,
        &projects,
        None,
        "Plan",
        "https://plan.example/",
    )
    .unwrap();
    let deep = edits::add_folder(store, &profile, &projects, None, "Deep").unwrap();
    edits::add_url(
        store,
        &profile,
        &deep,
        None,
        "Spec",
        "https://spec.example/",
    )
    .unwrap();
    (work, projects, deep)
}

#[gpui::test]
fn nested_folder_and_expanded_tree_stay_open_across_tab_switches(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    let existing = browser.active();
    seed_nested(&browser);
    let bookmarks_tab = browser.new_tab(cx, "ardia://bookmarks");
    browser.redraw(cx);

    click(&browser, cx, "bookmarks-folder:Work");
    double_click(&browser, cx, "bookmark-row:Projects");
    double_click(&browser, cx, "bookmark-row:Deep");
    assert!(browser.bounds(cx, "bookmark-row:Spec").is_some());
    assert!(browser.bounds(cx, "bookmarks-folder:Deep").is_some());
    assert!(browser.bounds(cx, "bookmark-row:Alpha").is_none());

    browser.new_tab(cx, "https://other.example/");
    browser.redraw(cx);
    browser.redraw(cx);

    browser.activate_tab(cx, &bookmarks_tab);
    browser.redraw(cx);
    assert!(browser.bounds(cx, "bookmark-row:Spec").is_some());
    assert!(browser.bounds(cx, "bookmarks-folder:Deep").is_some());
    assert!(browser.bounds(cx, "bookmark-row:Alpha").is_none());

    browser.activate_tab(cx, &existing);
    browser.redraw(cx);
    browser.activate_tab(cx, &bookmarks_tab);
    browser.redraw(cx);
    assert!(browser.bounds(cx, "bookmark-row:Spec").is_some());
    assert!(browser.bounds(cx, "bookmarks-folder:Deep").is_some());
    assert!(browser.bounds(cx, "bookmark-row:Alpha").is_none());
}

#[gpui::test]
fn collapsed_tree_and_search_state_persist_across_tab_switches(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    let other = browser.active();
    seed_nested(&browser);
    let bookmarks_tab = browser.new_tab(cx, "ardia://bookmarks?q=Spec");
    browser.redraw(cx);
    assert!(browser.bounds(cx, "bookmark-row:Spec").is_some());

    click(&browser, cx, "bookmarks-folder:Work");
    double_click(&browser, cx, "bookmark-row:Projects");
    double_click(&browser, cx, "bookmark-row:Deep");
    assert!(browser.bounds(cx, "bookmark-row:Spec").is_some());
    assert!(browser.bounds(cx, "bookmark-row:Alpha").is_none());

    browser.activate_tab(cx, &other);
    browser.redraw(cx);
    browser.activate_tab(cx, &bookmarks_tab);
    browser.redraw(cx);
    assert!(browser.bounds(cx, "bookmark-row:Spec").is_some());
    assert!(browser.bounds(cx, "bookmarks-folder:Deep").is_some());
    assert!(browser.bounds(cx, "bookmark-row:Alpha").is_none());

    browser.click(cx, "page-search");
    browser.typed(cx, "Plan");
    browser.redraw(cx);
    assert!(browser.bounds(cx, "bookmark-row:Plan").is_some());
    assert!(browser.bounds(cx, "bookmark-row:Spec").is_none());

    browser.activate_tab(cx, &other);
    browser.redraw(cx);
    browser.activate_tab(cx, &bookmarks_tab);
    browser.redraw(cx);
    assert!(browser.bounds(cx, "bookmark-row:Plan").is_some());
    assert!(browser.bounds(cx, "bookmark-row:Spec").is_none());

    browser.click(cx, "page-search");
    browser.keys(cx, "cmd-a backspace");
    browser.redraw(cx);
    assert!(browser.bounds(cx, "bookmark-row:Spec").is_some());

    let bar_row = browser.drawn(cx, "bookmarks-folder:Bookmarks Bar");
    let chevron = gpui::point(
        bar_row.left()
            + crate::scale::px(
                crate::primitives::tokens::spacing(theme::tokens::space::M)
                    + crate::pages::bookmarks::model::TREE_CHEVRON_BOX / 2.0,
            ),
        bar_row.center().y,
    );
    click_point(&browser, cx, chevron);
    assert!(browser.bounds(cx, "bookmarks-folder:Work").is_none());

    browser.activate_tab(cx, &other);
    browser.redraw(cx);
    browser.activate_tab(cx, &bookmarks_tab);
    browser.redraw(cx);
    assert!(browser.bounds(cx, "bookmarks-folder:Work").is_none());

    browser.act(
        cx,
        state::Action::UpdatePage {
            tab: bookmarks_tab,
            update: state::PageUpdate {
                url: Some("ardia://bookmarks?q=Alpha".into()),
                ..state::PageUpdate::default()
            },
        },
    );
    browser.redraw(cx);
    assert!(browser.bounds(cx, "bookmark-row:Alpha").is_some());
    assert!(browser.bounds(cx, "bookmark-row:Spec").is_none());
}

#[gpui::test]
fn deleted_remembered_folder_falls_back_to_bookmarks_bar_on_return(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    let other = browser.active();
    let (_, _, deep) = seed_nested(&browser);
    let bookmarks_tab = browser.new_tab(cx, "ardia://bookmarks");
    browser.redraw(cx);

    click(&browser, cx, "bookmarks-folder:Work");
    double_click(&browser, cx, "bookmark-row:Projects");
    double_click(&browser, cx, "bookmark-row:Deep");
    assert!(browser.bounds(cx, "bookmark-row:Spec").is_some());

    browser.activate_tab(cx, &other);
    browser.redraw(cx);
    edits::remove_many(browser.host.store(), &profile(&browser), &[deep]);

    browser.activate_tab(cx, &bookmarks_tab);
    browser.redraw(cx);
    assert!(browser.bounds(cx, "bookmark-row:Alpha").is_some());
    assert!(browser.bounds(cx, "bookmark-row:Spec").is_none());
}

#[gpui::test]
fn multiple_bookmarks_tabs_and_window_moves_keep_independent_folders_and_clean_up_on_close(
    cx: &mut TestAppContext,
) {
    let browser = Browser::open(cx);
    let owner = profile(&browser);
    seed_nested(&browser);
    let other_root = browser.state().bookmarks_of(&owner).unwrap().other();
    edits::add_url(
        browser.host.store(),
        &owner,
        &other_root,
        None,
        "Notes",
        "https://notes.example/",
    )
    .unwrap();

    browser.patch(
        cx,
        state::settings::SettingsPatch::new().set("autoHideTabs", true),
    );
    let tab_a = browser.new_tab(cx, "ardia://bookmarks");
    browser.redraw(cx);
    click(&browser, cx, "bookmarks-folder:Work");
    double_click(&browser, cx, "bookmark-row:Projects");
    double_click(&browser, cx, "bookmark-row:Deep");
    assert!(browser.bounds(cx, "bookmark-row:Spec").is_some());

    let tab_b = browser.new_tab(cx, "ardia://bookmarks");
    browser.redraw(cx);
    click(&browser, cx, "bookmarks-folder:Other Bookmarks");
    assert!(browser.bounds(cx, "bookmark-row:Notes").is_some());

    browser.activate_tab(cx, &tab_a);
    browser.redraw(cx);
    assert!(browser.bounds(cx, "bookmark-row:Spec").is_some());
    assert!(browser.bounds(cx, "bookmark-row:Notes").is_none());

    browser.activate_tab(cx, &tab_b);
    browser.redraw(cx);
    assert!(browser.bounds(cx, "bookmark-row:Notes").is_some());
    assert!(browser.bounds(cx, "bookmark-row:Spec").is_none());

    assert!(crate::pages::bookmarks::remembers_tab(&tab_a));
    assert!(crate::pages::bookmarks::remembers_tab(&tab_b));
    browser.close_tabs(cx, vec![tab_b.clone()]);
    browser.redraw(cx);
    assert!(!crate::pages::bookmarks::remembers_tab(&tab_b));
    assert!(crate::pages::bookmarks::remembers_tab(&tab_a));

    let second = browser
        .host
        .open_window(state::windows::WindowKind::Main, None)
        .expect("a second window");
    let shared: std::sync::Arc<dyn UiHost> = browser.host.clone();
    let second_handle = cx
        .update(|cx| {
            crate::open_browser_window(
                shared,
                crate::OpenWindowTarget {
                    window_id: second.clone(),
                    background: true,
                    ..crate::OpenWindowTarget::default()
                },
                cx,
            )
        })
        .expect("second window opens");
    let mut second_visual = gpui::VisualTestContext::from_window(second_handle, cx);
    second_visual.run_until_parked();
    browser.act(
        cx,
        state::Action::MoveTab {
            tab: tab_a.clone(),
            window: second.clone(),
            index: 0,
        },
    );
    browser.redraw(cx);
    let existing_in_second = browser
        .state()
        .window(second.as_str())
        .unwrap()
        .tab_ids
        .iter()
        .filter(|id| **id != tab_a)
        .cloned()
        .collect::<Vec<_>>();
    browser.close_tabs(cx, existing_in_second);
    browser.act(cx, state::Action::ActivateTab { tab: tab_a.clone() });
    second_visual.update(|window, _| window.refresh());
    second_visual.run_until_parked();
    browser.act(
        cx,
        state::Action::MoveTab {
            tab: tab_a.clone(),
            window: browser.window.clone(),
            index: 0,
        },
    );
    browser.act(cx, state::Action::ActivateTab { tab: tab_a.clone() });
    browser.redraw(cx);
    assert!(browser.bounds(cx, "bookmark-row:Spec").is_some());
    assert!(browser.bounds(cx, "bookmark-row:Alpha").is_none());
    assert!(
        cx.update(|cx| crate::window::forget::kept_for(&second, cx))
            .into_iter()
            .all(|(_, count)| count == 0)
    );
}

#[gpui::test]
fn bookmarks_tab_returning_to_undrawn_window_reloads_latest_state(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    seed_nested(&browser);
    let tab = browser.new_tab(cx, "ardia://bookmarks");
    browser.redraw(cx);

    click(&browser, cx, "bookmarks-folder:Work");
    assert!(browser.bounds(cx, "bookmark-row:Projects").is_some());
    assert!(browser.bounds(cx, "bookmark-row:Spec").is_none());

    let second_id = browser
        .host
        .open_window(state::windows::WindowKind::Main, None)
        .expect("a second window");
    let second = Browser::show(cx, browser.host.clone(), second_id);

    cx.set_loses_draws(browser.handle.into(), true);

    second.act(
        cx,
        state::Action::MoveTab {
            tab: tab.clone(),
            window: second.window.clone(),
            index: 0,
        },
    );
    second.activate_tab(cx, &tab);
    second.redraw(cx);
    assert!(second.bounds(cx, "bookmark-row:Projects").is_some());

    double_click(&second, cx, "bookmark-row:Projects");
    double_click(&second, cx, "bookmark-row:Deep");
    assert!(second.bounds(cx, "bookmark-row:Spec").is_some());

    let bar_row = second.drawn(cx, "bookmarks-folder:Bookmarks Bar");
    let chevron = gpui::point(
        bar_row.left()
            + crate::scale::px(
                crate::primitives::tokens::spacing(theme::tokens::space::M)
                    + crate::pages::bookmarks::model::TREE_CHEVRON_BOX / 2.0,
            ),
        bar_row.center().y,
    );
    click_point(&second, cx, chevron);
    assert!(second.bounds(cx, "bookmarks-folder:Work").is_none());

    second.click(cx, "page-search");
    second.typed(cx, "Plan");
    second.redraw(cx);
    assert!(second.bounds(cx, "bookmark-row:Plan").is_some());
    assert!(second.bounds(cx, "bookmark-row:Spec").is_none());

    second.act(
        cx,
        state::Action::MoveTab {
            tab: tab.clone(),
            window: browser.window.clone(),
            index: 0,
        },
    );
    second.act(cx, state::Action::ActivateTab { tab: tab.clone() });
    cx.set_loses_draws(browser.handle.into(), false);
    browser.redraw(cx);

    assert!(browser.bounds(cx, "bookmark-row:Plan").is_some());
    assert!(browser.bounds(cx, "bookmark-row:Spec").is_none());
    assert!(browser.bounds(cx, "bookmark-row:Projects").is_none());
    assert!(browser.bounds(cx, "bookmarks-folder:Work").is_none());

    browser.click(cx, "page-search");
    browser.keys(cx, "cmd-a backspace");
    browser.redraw(cx);
    assert!(browser.bounds(cx, "bookmark-row:Spec").is_some());
    assert!(browser.bounds(cx, "bookmark-row:Projects").is_none());
    assert!(browser.bounds(cx, "bookmark-row:Alpha").is_none());

    browser.click(cx, "page-search");
    browser.typed(cx, "Alpha");
    browser.redraw(cx);
    browser.redraw(cx);
    assert!(browser.bounds(cx, "bookmark-row:Alpha").is_some());
    assert!(browser.bounds(cx, "bookmark-row:Spec").is_none());
}
