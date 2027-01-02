use crate::common::{World, check_invariants};
use state::actions::{Action, NewTab};
use state::model::{Orientation, TabPin};
use state::settings::NewTabPosition;
use state::{TabId, WindowId};

struct Scene {
    w: World,
    win: WindowId,
    a: TabId,
    b: TabId,
    c: TabId,
}

fn scene(position: NewTabPosition) -> Scene {
    let mut w = World::new();
    let win = w
        .act(Action::OpenWindow {
            kind: state::windows::WindowKind::Main,
            profile: None,
            url: Some("https://start.com/".into()),
            frame: None,
        })
        .window
        .expect("a window");
    let [a, b, c] = ["a", "b", "c"].map(|name| w.open_tab(&win, &format!("{name}.com")));
    w.set_setting("newTabPosition", position);
    let mut s = Scene { w, win, a, b, c };
    s.show("b");
    s
}

impl Scene {
    fn tab(&self, name: &str) -> TabId {
        match name {
            "a" => self.a.clone(),
            "b" => self.b.clone(),
            _ => self.c.clone(),
        }
    }

    fn show(&mut self, name: &str) {
        let tab = self.tab(name);
        self.w.act(Action::ActivateTab { tab });
    }

    fn group(&mut self, names: &[&str]) {
        let tabs = names.iter().map(|name| self.tab(name)).collect();
        self.w.act(Action::GroupTabs {
            tabs,
            name: "Folder".into(),
            pinned: false,
        });
        self.show("b");
    }

    fn split(&mut self, names: &[&str]) {
        let tabs = names.iter().map(|name| self.tab(name)).collect();
        self.w.act(Action::SplitTabs {
            tabs,
            orientation: Orientation::Horizontal,
        });
    }

    fn new_tab(&mut self) -> TabId {
        self.open(NewTab {
            url: Some("https://new.com/".into()),
            ..NewTab::by_command()
        })
    }

    fn open(&mut self, tab: NewTab) -> TabId {
        self.w
            .act(Action::NewTab {
                window: self.win.clone(),
                tab,
            })
            .tab
            .expect("a tab")
    }

    fn link(&mut self, opener: &str, name: &str, background: bool) -> TabId {
        let opener = self.tab(opener);
        self.w
            .open_child(&self.win, &opener, &format!("{name}.com"), background)
    }

    fn duplicate(&mut self, name: &str) {
        let tab = self.tab(name);
        self.w.act(Action::DuplicateTab {
            tab,
            background: true,
        });
    }

    fn names(&self, tabs: &[TabId]) -> String {
        tabs.iter()
            .map(|t| {
                self.w.state.tabs[t]
                    .url
                    .trim_start_matches("https://")
                    .trim_end_matches('/')
                    .trim_end_matches(".com")
            })
            .collect::<Vec<_>>()
            .join(" ")
    }

    fn order(&self) -> String {
        check_invariants(&self.w.state);
        self.names(&self.w.order(&self.win))
    }

    fn folder(&self) -> String {
        let group = self.w.state.groups.values().next().expect("a folder");
        self.names(&group.tab_ids)
    }
}

fn above() -> Scene {
    scene(NewTabPosition::BeforeCurrent)
}

#[test]
fn a_new_tab_opens_directly_above_the_active_tab() {
    let mut s = above();
    let new = s.new_tab();
    assert_eq!(s.order(), "start a new b c");
    assert_eq!(s.w.active(&s.win), new);
}

#[test]
fn a_new_tab_opens_above_the_whole_split_from_either_pane() {
    for pane in ["a", "b"] {
        let mut s = above();
        s.split(&["a", "b"]);
        s.show(pane);
        s.new_tab();
        assert_eq!(s.order(), "start new a b c", "from {pane}");
    }
}

#[test]
fn a_new_tab_joins_the_active_tabs_group_directly_above_it() {
    let mut s = above();
    s.group(&["a", "b", "c"]);
    s.new_tab();
    assert_eq!(s.order(), "start a new b c");
    assert_eq!(s.folder(), "a new b c");
}

#[test]
fn a_new_tab_from_the_first_tab_of_a_group_becomes_the_groups_first() {
    let mut s = above();
    s.group(&["b", "c"]);
    s.new_tab();
    assert_eq!(s.order(), "start a new b c");
    assert_eq!(s.folder(), "new b c");
}

#[test]
fn a_tab_that_stays_out_of_the_group_opens_above_all_of_it() {
    for background in [false, true] {
        let mut s = above();
        s.group(&["a", "b", "c"]);
        s.open(NewTab {
            url: Some("https://new.com/".into()),
            background,
            ..NewTab::default()
        });
        assert_eq!(s.order(), "start new a b c", "background {background}");
        assert_eq!(s.folder(), "a b c");
    }
}

#[test]
fn a_new_tab_from_a_pinned_tab_is_the_first_regular_tab() {
    for pin in [TabPin::Row, TabPin::TILE] {
        let mut s = above();
        s.w.set_pin(&s.b.clone(), Some(pin));
        s.show("b");
        s.new_tab();
        assert_eq!(s.order(), "b new start a c");
    }
}

#[test]
fn a_new_tab_from_a_split_with_a_top_app_opens_above_the_regular_pane() {
    let mut s = above();
    s.w.set_pin(&s.a.clone(), Some(TabPin::TILE));
    let start = s.w.order(&s.win)[1].clone();
    s.w.close(&[&start]);
    let (a, b) = (s.a.clone(), s.b.clone());
    s.w.act(Action::SplitTabs {
        tabs: vec![a, b],
        orientation: Orientation::Horizontal,
    });
    s.show("b");
    s.new_tab();
    assert_eq!(s.order(), "a new b c");
}

#[test]
fn background_links_read_in_the_order_opened_above_their_page() {
    let mut s = above();
    s.link("b", "first", true);
    s.link("b", "second", true);
    assert_eq!(s.order(), "start a first second b c");
    assert_eq!(s.w.active(&s.win), s.b);
}

#[test]
fn background_links_join_their_pages_group_above_it() {
    let mut s = above();
    s.group(&["a", "b", "c"]);
    s.link("b", "first", true);
    s.link("b", "second", true);
    assert_eq!(s.order(), "start a first second b c");
    assert_eq!(s.folder(), "a first second b c");
}

#[test]
fn background_links_that_make_a_group_stay_above_their_page() {
    let mut s = above();
    s.w.set_setting("cmdClickCreatesTabGroup", true);
    s.link("b", "first", true);
    s.link("b", "second", true);
    assert_eq!(s.order(), "start a first second b c");
    assert_eq!(s.folder(), "first second b");
}

#[test]
fn background_links_from_a_split_open_above_all_of_it() {
    let mut s = above();
    s.split(&["a", "b"]);
    s.link("b", "first", true);
    s.link("b", "second", true);
    assert_eq!(s.order(), "start first second a b c");
}

#[test]
fn a_foreground_link_opens_directly_above_its_page() {
    let mut s = above();
    let link = s.link("b", "link", false);
    assert_eq!(s.order(), "start a link b c");
    assert_eq!(s.w.active(&s.win), link);
}

#[test]
fn links_from_a_pinned_page_keep_their_place_at_the_top() {
    let mut s = above();
    s.w.set_pin(&s.b.clone(), Some(TabPin::Row));
    s.link("b", "first", true);
    s.link("b", "second", true);
    assert_eq!(s.order(), "b first second start a c");
}

#[test]
fn a_peek_opened_as_a_tab_lands_above_its_page() {
    let mut s = above();
    s.w.act(Action::OpenPeek {
        window: s.win.clone(),
        url: "https://peek.com/".into(),
        source: Some(s.b.clone()),
    });
    s.w.act(Action::PromotePeek {
        window: s.win.clone(),
    });
    assert_eq!(s.order(), "start a peek b c");
}

#[test]
fn a_duplicate_opens_directly_above_its_source() {
    let mut s = above();
    s.duplicate("c");
    let order = s.w.order(&s.win);
    assert_eq!(s.order(), "start a b c c");
    assert_eq!(order[4], s.c);
}

#[test]
fn a_duplicate_in_a_group_opens_directly_above_its_source() {
    let mut s = above();
    s.group(&["a", "b", "c"]);
    s.duplicate("b");
    let order = s.w.order(&s.win);
    assert_eq!(s.order(), "start a b b c");
    assert_eq!(s.folder(), "a b b c");
    assert_eq!(order[3], s.b);
}

#[test]
fn a_duplicate_from_a_split_opens_above_all_of_it() {
    let mut s = above();
    s.split(&["a", "b"]);
    s.duplicate("b");
    assert_eq!(s.order(), "start b a b c");
}

#[test]
fn below_the_current_tab_still_puts_links_and_duplicates_below() {
    let mut s = scene(NewTabPosition::NextToCurrent);
    s.link("b", "first", true);
    s.link("b", "second", true);
    assert_eq!(s.order(), "start a b first second c");
    s.duplicate("a");
    let order = s.w.order(&s.win);
    assert_eq!(s.order(), "start a a b first second c");
    assert_eq!(order[1], s.a);
}
