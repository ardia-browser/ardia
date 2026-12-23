use ardia_state::{Action, ProfileId};
use gpui::TestAppContext;

use super::support::Browser;

const ARDIA: &str = "https://github.com/ardia-browser/ardia";
const DECOY: &str = "https://ardiatest.example/";

fn with_history(cx: &mut TestAppContext) -> (Browser, ProfileId) {
    let browser = Browser::open(cx);
    let profile = browser
        .state()
        .window(browser.window.as_str())
        .map(|w| w.profile_id.clone())
        .expect("a profile");
    let entries = [(DECOY, "Not it", 40), (ARDIA, "ardia-browser/ardia", 1)]
        .map(|(url, title, visits)| ardia_state::history::HistoryEntry {
            url: url.into(),
            title: title.into(),
            favicon: None,
            visits,
            last_visit: ardia_state::store::now_ms(),
            visit_times: Vec::new(),
        })
        .to_vec();
    browser.act(
        cx,
        Action::ReplaceHistory {
            profile: profile.clone(),
            entries,
        },
    );
    (browser, profile)
}

fn first(browser: &Browser, cx: &mut TestAppContext) -> Option<String> {
    browser.view(cx, |view| {
        let row = view.panel.result.items.first()?;
        row.url().map(str::to_owned)
    })
}

fn pick(browser: &Browser, cx: &mut TestAppContext, url: &str) {
    browser.keys(cx, "cmd-t");
    browser.typed(cx, "ardia");
    let at = browser.view(cx, |view| {
        view.panel
            .result
            .items
            .iter()
            .position(|row| row.url() == Some(url))
    });
    for _ in 0..at.expect("the page is listed") {
        browser.keys(cx, "down");
    }
    browser.keys(cx, "enter");
    cx.run_until_parked();
}

#[gpui::test]
fn enter_opens_the_page_picked_twice_for_the_same_text(cx: &mut TestAppContext) {
    let (browser, profile) = with_history(cx);
    for expected in [DECOY, DECOY, ARDIA] {
        browser.keys(cx, "cmd-t");
        browser.typed(cx, "ardia");
        assert_eq!(first(&browser, cx).as_deref(), Some(expected));
        browser.keys(cx, "escape");
        browser.keys(cx, "escape");
        cx.run_until_parked();
        if expected == DECOY {
            pick(&browser, cx, ARDIA);
        }
    }
    browser.act(
        cx,
        Action::RemoveHistory {
            profile,
            url: ARDIA.into(),
        },
    );
    assert!(browser.state().typed_redirects.is_empty());
}
