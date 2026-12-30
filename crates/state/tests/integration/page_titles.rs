use crate::common::World;
use state::actions::{Action, PageUpdate};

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
