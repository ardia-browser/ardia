use crate::common::World;
use state::actions::{Action, NewTab, PageUpdate};
use state::{TabId, Topics};

fn update(w: &mut World, tab: &TabId, update: PageUpdate) -> state::ChangeSet {
    w.act(Action::UpdatePage {
        tab: tab.clone(),
        update,
    })
    .changes
}

#[test]
fn a_progress_tick_is_marked_progress_only_and_a_title_as_page_details() {
    let mut w = World::new();
    let win = w.open();
    let tab = w.open_tab(&win, "https://a.test/");
    let tick = update(
        &mut w,
        &tab,
        PageUpdate {
            progress: Some(0.4),
            ..PageUpdate::default()
        },
    );
    assert!(tick.progress_only && tick.page_details_only);
    assert_eq!(tick.tabs, vec![tab.clone()]);
    assert!(Topics::LIVE.contains(tick.topics));
    let title = update(
        &mut w,
        &tab,
        PageUpdate {
            title: Some("A".into()),
            progress: Some(0.6),
            ..PageUpdate::default()
        },
    );
    assert!(!title.progress_only, "a title is more than progress");
    assert!(
        title.page_details_only,
        "a title alone needs no engine reconcile"
    );
    let loading = update(
        &mut w,
        &tab,
        PageUpdate {
            loading: Some(true),
            progress: Some(0.1),
            ..PageUpdate::default()
        },
    );
    assert!(!loading.progress_only, "the loading spinner changes rows");
    let moved = update(
        &mut w,
        &tab,
        PageUpdate {
            url: Some("https://b.test/".into()),
            ..PageUpdate::default()
        },
    );
    assert!(!moved.progress_only && !moved.page_details_only);
    let other = w.act(Action::ActivateTab { tab: tab.clone() }).changes;
    assert!(!other.progress_only && !other.page_details_only);
}

#[test]
fn a_same_url_update_that_wakes_a_sleeping_page_is_not_progress_only() {
    let mut w = World::new();
    let win = w.open();
    let shown = w.open_tab(&win, "https://a.test/");
    let asleep = w.open_tab(&win, "https://b.test/");
    w.act(Action::ActivateTab { tab: shown });
    w.act(Action::SleepTabs {
        tabs: vec![asleep.clone()],
    });
    let before = w.state.tab(asleep.as_str()).cloned().expect("the tab");
    assert!(
        !before.page.has_page(),
        "the tab sleeps: {:?}",
        before.page.kind
    );
    let woke = update(
        &mut w,
        &asleep,
        PageUpdate {
            url: Some(before.url.clone()),
            progress: Some(0.3),
            ..PageUpdate::default()
        },
    );
    let after = w.state.tab(asleep.as_str()).cloned().expect("the tab");
    assert_ne!(before.page, after.page, "the update gave the tab a page");
    assert!(
        !woke.progress_only,
        "a page that changed kind needs its row redrawn"
    );
    assert!(
        !woke.page_details_only,
        "a page that changed kind needs the engine to reconcile"
    );
    assert!(
        woke.topics.contains(Topics::TABS),
        "a tab that gained a page is a tab change for tab watchers"
    );
}

#[test]
fn a_same_url_update_that_clears_a_pending_navigation_is_not_progress_only() {
    let mut w = World::new();
    let win = w.open();
    let tab = w.open_tab(&win, "https://a.test/");
    w.act(Action::Navigate {
        tab: tab.clone(),
        input: "https://c.test/".into(),
    });
    let pending = w.state.tab(tab.as_str()).cloned().expect("the tab");
    assert_eq!(pending.live.navigation.as_deref(), Some("https://c.test/"));
    let cleared = update(
        &mut w,
        &tab,
        PageUpdate {
            url: Some("https://a.test/".into()),
            progress: Some(0.5),
            ..PageUpdate::default()
        },
    );
    let after = w.state.tab(tab.as_str()).cloned().expect("the tab");
    assert_eq!(after.live.navigation, None);
    assert!(
        !cleared.progress_only,
        "clearing the pending navigation is more than a progress tick"
    );
    assert!(
        !cleared.page_details_only,
        "the engine reconciles a cleared navigation"
    );
}

const SENT: &str = "Invoice \u{202e}4321\u{2028}end\u{2067}";
const SHOWN: &str = "Invoice 4321 end";
const HEBREW: &str = "שלום\u{200f} (2)";

#[test]
fn a_page_title_is_cleaned_wherever_it_is_kept() {
    let mut w = World::new();
    let window = w.open();
    let page = "https://page.test/";
    let revisited = "https://revisited.test/";
    let tab = w.open_tab(&window, page);
    let profile = w.default_profile();
    w.act(Action::UpdatePage {
        tab: tab.clone(),
        update: PageUpdate {
            title: Some(SENT.into()),
            ..PageUpdate::default()
        },
    });
    for (url, title) in [(page, SENT), (revisited, "Before")] {
        w.act(Action::RecordVisit {
            profile: profile.clone(),
            url: url.into(),
            title: title.into(),
            favicon: None,
        });
    }
    w.act(Action::UpdateVisit {
        profile: profile.clone(),
        url: revisited.into(),
        title: SENT.into(),
        favicon: None,
    });
    w.act(Action::RecordTypedRedirect {
        profile: profile.clone(),
        url: "https://typed.test/".into(),
        target_url: page.into(),
        title: SENT.into(),
        favicon: None,
        counts_visit: true,
    });

    let history = w.state.history_of(&profile).expect("history");
    let visit = |url: &str| history.get(url).expect("a visit").title.clone();
    assert_eq!(
        [
            w.state.tab(tab.as_str()).expect("the tab").title.clone(),
            visit(page),
            visit(revisited),
            w.state.suggestion_redirects(&profile)[0].title.clone(),
        ],
        [SHOWN; 4]
    );
}

#[test]
fn a_page_title_brought_from_another_browser_is_cleaned() {
    let mut w = World::new();
    let window = w.open();
    let snapshot = serde_json::from_value(serde_json::json!({
        "url": "https://page.test/",
        "title": SENT,
        "profileId": w.default_profile().as_str(),
    }))
    .expect("a tab snapshot");
    let tab = w
        .act(Action::NewTab {
            window,
            tab: NewTab::restoring(snapshot),
        })
        .tab
        .expect("a tab");
    assert_eq!(w.state.tab(tab.as_str()).expect("the tab").title, SHOWN);
}

#[test]
fn a_page_title_keeps_the_marks_hebrew_needs() {
    let mut w = World::new();
    let window = w.open();
    let tab = w.open_tab(&window, "https://page.test/");
    w.act(Action::UpdatePage {
        tab: tab.clone(),
        update: PageUpdate {
            title: Some(HEBREW.into()),
            ..PageUpdate::default()
        },
    });
    assert_eq!(w.state.tab(tab.as_str()).expect("the tab").title, HEBREW);
}
