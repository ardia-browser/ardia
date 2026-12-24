use ardia_state::omnibox::picks::ChosenRow;
use ardia_state::splits::SplitSide;
use ardia_state::{Action, ProfileId};
use gpui::TestAppContext;

use super::little_ardia_counts::little_ardia;
use super::support::{Browser, OpenWindow, chord};
use crate::UiHost;
use crate::mock::MockUiHost;

const ARDIA: &str = "https://github.com/ardia-browser/ardia";
const DECOY: &str = "https://ardiatest.example/";

fn with_history(cx: &mut TestAppContext) -> (Browser, ProfileId) {
    let browser = Browser::open(cx);
    let profile = browser
        .state()
        .window(browser.window.as_str())
        .map(|w| w.profile_id.clone())
        .expect("a profile");
    browser.act(cx, visited(&profile));
    (browser, profile)
}

fn visited(profile: &ProfileId) -> Action {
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
    Action::ReplaceHistory {
        profile: profile.clone(),
        entries,
    }
}

fn learned(state: &ardia_state::BrowserState, profile: &ProfileId) -> Option<String> {
    state
        .learned_pick(profile, "ardia", ardia_state::store::now_ms())
        .map(|pick| pick.url.to_owned())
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

#[gpui::test]
fn a_pick_in_an_empty_split_pane_counts_with_the_command_bars(cx: &mut TestAppContext) {
    let (browser, profile) = with_history(cx);
    let earlier = ChosenRow {
        text: "ardia".into(),
        url: Some(ARDIA.into()),
    };
    browser.act(cx, Action::RecordPick(profile.clone(), earlier));
    assert_eq!(learned(&browser.state(), &profile), None);
    browser.act(
        cx,
        Action::OpenSplitPane {
            window: browser.window.clone(),
            side: SplitSide::Right,
            url: None,
        },
    );
    browser.redraw(cx);
    let empty = browser.active();
    browser.typed(cx, "ardia");
    let at = browser.view(cx, |view| {
        let pane = view.split_empty.panes.get(&empty)?;
        let rows = &pane.panel.result.items;
        rows.iter().position(|row| row.url() == Some(ARDIA))
    });
    for _ in 0..at.expect("the page is listed") {
        browser.keys(cx, "down");
    }
    browser.keys(cx, "enter");
    cx.run_until_parked();
    assert_eq!(learned(&browser.state(), &profile).as_deref(), Some(ARDIA));
}

#[gpui::test]
fn little_ardia_learns_its_picks_too(cx: &mut TestAppContext) {
    let host = MockUiHost::fresh();
    let (handle, _) = little_ardia(cx, &host, true);
    let window = handle.read_view(cx, |view, _| view.window_id.clone());
    let profile = host
        .store()
        .snapshot()
        .window(window.as_str())
        .map(|w| w.profile_id.clone())
        .expect("a profile");
    host.dispatch(visited(&profile));
    cx.run_until_parked();
    for expected in [None, Some(ARDIA)] {
        cx.simulate_keystrokes(handle.into(), &chord("cmd-l"));
        cx.run_until_parked();
        cx.simulate_input(handle.into(), "ardia");
        cx.run_until_parked();
        let at = handle.read_view(cx, |view, _| {
            let rows = &view.panel().result.items;
            rows.iter().position(|row| row.url() == Some(ARDIA))
        });
        for _ in 0..at.expect("the page is listed") {
            cx.simulate_keystrokes(handle.into(), "down");
        }
        cx.simulate_keystrokes(handle.into(), "enter");
        cx.run_until_parked();
        assert_eq!(
            learned(&host.store().snapshot(), &profile).as_deref(),
            expected
        );
    }
}
