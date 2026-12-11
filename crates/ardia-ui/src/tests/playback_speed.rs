use ardia_state::{Action, TabId};
use gpui::TestAppContext;

use crate::UiHost;
use crate::media::mini_player::now_ms;
use crate::media::session::{MediaAction, NowPlaying};
use crate::media::speed::OFFERED;
use crate::mock::HostCall;
use crate::msg::{MenuTarget, Msg};
use crate::tests::support::Browser;

fn playing_at(rate: f64) -> NowPlaying {
    NowPlaying::sanitized(&serde_json::json!({
        "title": "A Talk",
        "playbackState": "playing",
        "position": 30.0,
        "duration": 3600.0,
        "playbackRate": rate,
        "timestamp": now_ms(),
        "actions": ["play", "pause"],
        "controllable": true,
        "hasVideo": true,
    }))
    .expect("a report")
}

fn rates_sent(browser: &Browser, tab: &TabId) -> Vec<f64> {
    browser
        .host
        .calls()
        .iter()
        .filter_map(|call| match call {
            HostCall::MediaAction {
                tab: at,
                action: MediaAction::SetRate(rate),
            } if at == tab => Some(*rate),
            _ => None,
        })
        .collect()
}

fn video_tab(browser: &Browser, cx: &mut TestAppContext, rate: Option<f64>) -> TabId {
    let tab = browser.new_tab(cx, "https://talks.example.com/watch");
    browser.act(cx, Action::ActivateTab { tab: tab.clone() });
    browser
        .host
        .set_now_playing(&tab, rate.map(playing_at), now_ms());
    browser.redraw(cx);
    tab
}

fn run(browser: &Browser, cx: &mut TestAppContext, command: &str) {
    browser
        .handle
        .update(cx, |view, window, cx| view.run_command(command, window, cx))
        .expect("command");
}

fn open_tab_menu(browser: &Browser, cx: &mut TestAppContext, tab: &TabId) {
    browser
        .handle
        .update(cx, |view, window, cx| {
            view.handle(
                Msg::Menu(Some((
                    MenuTarget::Tab(tab.clone()),
                    gpui::point(gpui::px(400.), gpui::px(60.)),
                ))),
                window,
                cx,
            )
        })
        .expect("open");
    browser.redraw(cx);
}

#[gpui::test]
fn a_playing_tabs_menu_offers_playback_speed_and_a_quiet_tabs_menu_does_not(
    cx: &mut TestAppContext,
) {
    let browser = Browser::open(cx);
    let quiet = video_tab(&browser, cx, None);
    open_tab_menu(&browser, cx, &quiet);
    assert!(
        browser.bounds(cx, "menu-playbackSpeed").is_none(),
        "a tab with nothing to play has no speed"
    );
    let talk = video_tab(&browser, cx, Some(1.5));
    open_tab_menu(&browser, cx, &talk);
    assert_eq!(
        browser.bounds(cx, "menu-playbackSpeed").is_some(),
        OFFERED,
        "a playing tab's menu offers Playback Speed where the page can take it"
    );
}

#[gpui::test]
fn choosing_a_speed_sets_it_on_the_page_and_the_player_follows_at_once(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    let talk = video_tab(&browser, cx, Some(1.0));
    browser
        .handle
        .update(cx, |view, window, cx| {
            view.handle(
                Msg::PlaybackSpeed {
                    tab: talk.clone(),
                    rate: 2.0,
                },
                window,
                cx,
            )
        })
        .expect("choose");
    assert_eq!(rates_sent(&browser, &talk), [2.0]);
    let rate = browser.host.media_session(&talk).map(|s| s.now.rate);
    assert_eq!(
        rate,
        Some(2.0),
        "the session shows the new speed before the page reports"
    );
}

#[gpui::test]
fn the_speed_commands_step_the_shown_pages_media_and_do_nothing_without_it(
    cx: &mut TestAppContext,
) {
    let browser = Browser::open(cx);
    let quiet = video_tab(&browser, cx, None);
    run(&browser, cx, "playbackSpeed:faster");
    assert!(
        rates_sent(&browser, &quiet).is_empty(),
        "no media, no speed change"
    );
    let talk = video_tab(&browser, cx, Some(1.0));
    run(&browser, cx, "playbackSpeed:faster");
    run(&browser, cx, "playbackSpeed:faster");
    run(&browser, cx, "playbackSpeed:slower");
    run(&browser, cx, "playbackSpeed:normal");
    let expected: &[f64] = if OFFERED {
        &[1.25, 1.5, 1.25, 1.0]
    } else {
        &[]
    };
    assert_eq!(rates_sent(&browser, &talk), expected);
}
