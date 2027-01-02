use crate::common::{World, check_invariants};
use state::actions::{Action, NewTab};
use state::ids::{TabId, WindowId};
use state::model::TabPin;
use state::settings::NewTabPosition;
use state::windows::WindowKind;

fn window_with_page(w: &mut World, url: &str) -> (WindowId, TabId) {
    let window = w
        .act(Action::OpenWindow {
            kind: WindowKind::Main,
            profile: None,
            url: Some(url.into()),
            frame: None,
        })
        .window
        .expect("a window");
    let page = w.active(&window);
    assert_eq!(w.order(&window), std::slice::from_ref(&page));
    (window, page)
}

fn world(reuse: bool) -> (World, WindowId, TabId) {
    let mut w = World::new();
    let (window, page) = window_with_page(&mut w, "https://page.test/");
    w.set_setting("newTabOpens", "page");
    w.set_setting("reuseEmptyNewTab", reuse);
    (w, window, page)
}

fn press(w: &mut World, window: &WindowId) -> TabId {
    open(w, window, NewTab::by_command())
}

fn open(w: &mut World, window: &WindowId, tab: NewTab) -> TabId {
    let opened = w
        .act(Action::NewTab {
            window: window.clone(),
            tab,
        })
        .tab
        .expect("a tab");
    check_invariants(&w.state);
    opened
}

#[test]
fn off_by_default_every_press_opens_another_tab() {
    let mut w = World::new();
    let (window, _) = window_with_page(&mut w, "https://page.test/");
    let before = w.order(&window).len();
    for pressed in 1..=3 {
        press(&mut w, &window);
        assert_eq!(w.order(&window).len(), before + pressed);
    }
}

#[test]
fn repeated_presses_stay_on_one_empty_tab() {
    let (mut w, window, page) = world(true);
    let blank = press(&mut w, &window);
    let tabs = w.order(&window);
    assert_eq!(tabs, [page, blank.clone()]);
    for _ in 0..5 {
        assert_eq!(press(&mut w, &window), blank);
        assert_eq!(w.active(&window), blank);
        assert_eq!(w.order(&window), tabs);
    }
}

#[test]
fn a_press_on_a_page_goes_back_to_the_empty_tab() {
    let (mut w, window, page) = world(true);
    let blank = press(&mut w, &window);
    let tabs = w.order(&window);
    w.act(Action::ActivateTab { tab: page });
    assert_eq!(press(&mut w, &window), blank);
    assert_eq!(w.active(&window), blank);
    assert_eq!(w.order(&window), tabs);
}

#[test]
fn a_tab_that_went_somewhere_is_never_reused() {
    let (mut w, window, _) = world(true);
    let used = press(&mut w, &window);
    w.act(Action::Navigate {
        tab: used.clone(),
        input: "https://used.test/".into(),
    });
    let next = press(&mut w, &window);
    assert_ne!(next, used);
    assert_eq!(w.active(&window), next);
}

#[test]
fn a_pinned_empty_tab_is_never_reused() {
    let (mut w, window, _) = world(true);
    let pinned = press(&mut w, &window);
    w.set_pin(&pinned, Some(TabPin::Row));
    assert_ne!(press(&mut w, &window), pinned);
}

#[test]
fn an_empty_tab_opened_inside_a_folder_is_reused() {
    let (mut w, window, page) = world(true);
    let below = w.open_tab(&window, "https://below.test/");
    w.act(Action::GroupTabs {
        tabs: vec![page.clone(), below],
        name: "Folder".into(),
        pinned: false,
    });
    w.set_setting("newTabPosition", NewTabPosition::NextToCurrent);
    w.act(Action::ActivateTab { tab: page.clone() });
    let blank = press(&mut w, &window);
    assert!(w.state.group_of(blank.as_str()).is_some());
    assert_eq!(press(&mut w, &window), blank);
    w.act(Action::ActivateTab { tab: page });
    assert_eq!(press(&mut w, &window), blank);
}

#[test]
fn an_empty_tab_in_another_folder_is_left_alone() {
    let (mut w, window, page) = world(true);
    let below = w.open_tab(&window, "https://below.test/");
    let outside = w.open_tab(&window, "https://outside.test/");
    w.act(Action::GroupTabs {
        tabs: vec![page.clone(), below],
        name: "Folder".into(),
        pinned: false,
    });
    w.set_setting("newTabPosition", NewTabPosition::NextToCurrent);
    w.act(Action::ActivateTab { tab: page });
    let filed = press(&mut w, &window);
    assert!(w.state.group_of(filed.as_str()).is_some());
    w.act(Action::ActivateTab {
        tab: outside.clone(),
    });
    let loose = press(&mut w, &window);
    assert_ne!(loose, filed);
    assert!(w.state.group_of(loose.as_str()).is_none());
    w.act(Action::ActivateTab { tab: outside });
    assert_eq!(press(&mut w, &window), loose);
}

#[test]
fn each_window_and_profile_keeps_its_own_empty_tab() {
    let (mut w, first, _) = world(true);
    let blank = press(&mut w, &first);
    let (second, _) = window_with_page(&mut w, "https://second.test/");
    let other = press(&mut w, &second);
    assert_ne!(other, blank);
    let work = w.create_profile("Work");
    w.act(Action::SwitchProfile {
        window: first.clone(),
        profile: work,
    });
    assert_ne!(press(&mut w, &first), blank);
}

#[test]
fn only_a_plain_new_tab_command_reuses_the_empty_tab() {
    let (mut w, window, page) = world(true);
    let blank = press(&mut w, &window);
    let asked = [
        NewTab::default(),
        NewTab {
            url: Some("https://asked.test/".into()),
            ..NewTab::by_command()
        },
        NewTab {
            background: true,
            ..NewTab::by_command()
        },
        NewTab {
            opener: Some(page),
            ..NewTab::by_command()
        },
        NewTab {
            index: Some(0),
            ..NewTab::by_command()
        },
    ];
    for tab in asked {
        w.act(Action::ActivateTab { tab: blank.clone() });
        assert_ne!(open(&mut w, &window, tab), blank);
    }
}

#[test]
fn the_command_bar_setting_leaves_new_tabs_alone() {
    let (mut w, window, _) = world(true);
    let blank = press(&mut w, &window);
    w.set_setting("newTabOpens", "commandBar");
    assert_ne!(press(&mut w, &window), blank);
}
