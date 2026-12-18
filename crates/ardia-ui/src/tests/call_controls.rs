use std::time::Duration;

use ardia_state::model::TabPin;
use ardia_state::{Action, TabId};
use gpui::TestAppContext;

use super::a11y_labels::spoken;
use super::media_sessions::set_sidebar_width;
use super::support::{Browser, leak};
use crate::UiHost;
use crate::host_data::MediaCapture;
use crate::media::call::{CallControl, CallMute};
use crate::media::mini_player::now_ms;
use crate::media::session::NowPlaying;
use crate::mock::HostCall;

fn capture(camera: bool, microphone: bool) -> MediaCapture {
    MediaCapture {
        camera,
        microphone,
        screen: false,
    }
}

fn report(json: serde_json::Value) -> Option<NowPlaying> {
    Some(NowPlaying::sanitized(&json).expect("a report"))
}

fn song() -> Option<NowPlaying> {
    report(serde_json::json!({
        "title": "A Song",
        "playbackState": "playing",
        "position": 30.0,
        "duration": 240.0,
        "playbackRate": 1.0,
        "timestamp": now_ms(),
        "actions": ["play", "pause"],
        "controllable": true,
    }))
}

fn card_key(browser: &Browser) -> String {
    let profile = browser
        .state()
        .window(browser.window.as_str())
        .expect("window")
        .profile_id
        .clone();
    format!("sidebar-player:{}:{}", browser.window, profile)
}

fn call_in_background(
    cx: &mut TestAppContext,
    browser: &Browser,
    access: MediaCapture,
    page: Option<NowPlaying>,
) -> TabId {
    let first = browser.active();
    let tab = browser.new_tab(cx, "https://chat.example.com/voice");
    browser.act(cx, Action::ActivateTab { tab: tab.clone() });
    browser.host.set_media_access(&tab, access);
    browser.host.set_now_playing(&tab, page, now_ms());
    browser.act(cx, Action::ActivateTab { tab: first });
    browser.redraw(cx);
    tab
}

fn open_card(browser: &Browser, cx: &mut TestAppContext) {
    let card = browser.bounds(cx, "sidebar-player").expect("the card");
    let mut visual = gpui::VisualTestContext::from_window(browser.handle.into(), cx);
    visual.simulate_mouse_move(card.center(), None, gpui::Modifiers::none());
    visual.run_until_parked();
    for _ in 0..4 {
        crate::sidebar::motion_clock::advance(Duration::from_millis(200));
        browser.redraw(cx);
    }
}

fn shown(browser: &Browser, cx: &mut TestAppContext, key: &str, slot: &str) -> bool {
    browser.bounds(cx, leak(format!("{key}:{slot}"))).is_some()
}

fn says(browser: &Browser, cx: &mut TestAppContext, label: &str) -> bool {
    spoken(cx, browser.handle.into())
        .iter()
        .any(|node| node.label == label)
}

fn call_presses(browser: &Browser) -> Vec<(TabId, CallControl)> {
    browser
        .host
        .calls()
        .into_iter()
        .filter_map(|call| match call {
            HostCall::Call(tab, control) => Some((tab, control)),
            _ => None,
        })
        .collect()
}

#[gpui::test]
fn a_tab_using_the_mic_with_nothing_playing_gets_a_call_card(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    call_in_background(cx, &browser, capture(false, true), None);
    assert!(
        browser.bounds(cx, "sidebar-player").is_some(),
        "a voice channel with nothing playing still gets a card"
    );
    let key = card_key(&browser);
    assert!(
        shown(&browser, cx, &key, "call-resting"),
        "the resting card offers the mic"
    );
    assert!(shown(&browser, cx, &key, "call-microphone"));
    for gone in ["call-camera", "call-hang-up", "back", "ahead", "play:true"] {
        assert!(!shown(&browser, cx, &key, gone), "no {gone} button");
    }
}

#[gpui::test]
fn the_mic_and_camera_buttons_mute_in_the_browser_and_show_off(cx: &mut TestAppContext) {
    crate::sidebar::motion_clock::step_by_hand();
    let sharing = super::page_chrome_counts::sharing_on("call-buttons");
    let browser = Browser::open(cx);
    let tab = call_in_background(cx, &browser, capture(true, true), None);
    open_card(&browser, cx);
    let key = card_key(&browser);
    assert!(says(&browser, cx, "Mute Microphone"));
    assert!(says(&browser, cx, "Turn Off Camera"));

    browser.click(cx, leak(format!("{key}:call-microphone")));
    browser.redraw(cx);
    assert_eq!(
        browser.host.call_mute(&tab),
        CallMute {
            microphone: true,
            camera: false
        }
    );
    assert!(says(&browser, cx, "Unmute Microphone"), "the mic shows off");

    browser.click(cx, leak(format!("{key}:call-camera")));
    browser.redraw(cx);
    assert!(browser.host.call_mute(&tab).camera);
    assert!(says(&browser, cx, "Turn On Camera"), "the camera shows off");

    browser.click(cx, leak(format!("{key}:call-microphone")));
    browser.redraw(cx);
    assert!(!browser.host.call_mute(&tab).microphone);
    assert!(says(&browser, cx, "Mute Microphone"));
    assert_eq!(
        call_presses(&browser),
        vec![
            (tab.clone(), CallControl::Microphone),
            (tab.clone(), CallControl::Camera),
            (tab.clone(), CallControl::Microphone),
        ]
    );
    let state = browser.state();
    assert!(
        !ardia_state::mute::silenced(&state, state.tab(tab.as_str()).expect("the tab")),
        "the mic button never mutes what you hear"
    );
    assert!(
        !browser
            .host
            .calls()
            .iter()
            .any(|call| matches!(call, HostCall::MediaAction { .. })),
        "the call is never paused or skipped"
    );
    let taken = super::page_chrome_counts::taken(&sharing);
    assert_eq!(taken("media_card_call_microphone_mutes"), 2);
    assert_eq!(taken("media_card_call_camera_mutes"), 1);
    crate::sidebar::motion_clock::run_freely();
}

#[gpui::test]
fn leave_call_shows_only_when_the_page_offers_it(cx: &mut TestAppContext) {
    crate::sidebar::motion_clock::step_by_hand();
    let browser = Browser::open(cx);
    let tab = call_in_background(cx, &browser, capture(false, true), None);
    let key = card_key(&browser);
    assert!(!shown(&browser, cx, &key, "call-hang-up"));

    let meet = report(serde_json::json!({
        "title": "Standup",
        "playbackState": "none",
        "actions": ["hangup"],
        "controllable": false,
    }));
    browser.host.set_now_playing(&tab, meet, now_ms());
    browser.redraw(cx);
    open_card(&browser, cx);
    assert!(says(&browser, cx, "Leave Call"));
    browser.click(cx, leak(format!("{key}:call-hang-up")));
    assert_eq!(
        call_presses(&browser),
        vec![(tab.clone(), CallControl::HangUp)]
    );
    assert_eq!(
        browser.host.call_mute(&tab),
        CallMute::default(),
        "hanging up mutes nothing"
    );
    crate::sidebar::motion_clock::run_freely();
}

#[gpui::test]
fn an_open_call_card_is_compact_and_cannot_be_closed(cx: &mut TestAppContext) {
    crate::sidebar::motion_clock::step_by_hand();
    let browser = Browser::open(cx);
    call_in_background(cx, &browser, capture(true, true), None);
    open_card(&browser, cx);
    let card = browser.bounds(cx, "sidebar-player").expect("the card");
    assert!(
        (f32::from(card.size.height) - crate::media::sidebar_player::CALL_EXPANDED_HEIGHT).abs()
            < 0.5,
        "a call card opens to 76pt, not the song card's 94pt: {:?}",
        card.size.height
    );
    assert!(
        browser.bounds(cx, "sidebar-player-close").is_none(),
        "a call card stays until the call ends"
    );
    assert!(says(&browser, cx, "Using Your Microphone and Camera"));
    let key = card_key(&browser);
    let mic = browser
        .bounds(cx, leak(format!("{key}:call-microphone")))
        .expect("the mic");
    let camera = browser
        .bounds(cx, leak(format!("{key}:call-camera")))
        .expect("the camera");
    assert!(
        camera.origin.x < mic.origin.x,
        "the mic keeps the right edge, where the resting mic sits"
    );
    assert!(
        browser.bounds(cx, "sidebar-call-subtitle").is_some(),
        "the subtitle carries the site and the call time"
    );
    crate::sidebar::motion_clock::run_freely();
}

#[gpui::test]
fn leave_call_centers_on_the_card_and_never_overlaps_its_neighbours_at_minimum_width(
    cx: &mut TestAppContext,
) {
    crate::sidebar::motion_clock::step_by_hand();
    let browser = Browser::open(cx);
    let hang_up = report(serde_json::json!({
        "title": "Standup",
        "playbackState": "none",
        "actions": ["hangup"],
        "controllable": false,
    }));
    call_in_background(cx, &browser, capture(true, true), hang_up);
    let key = card_key(&browser);
    for width in [
        ardia_theme::layout::DEFAULT_SIDEBAR_WIDTH,
        ardia_theme::layout::SIDEBAR_MIN_WIDTH,
    ] {
        set_sidebar_width(&browser, cx, width);
        open_card(&browser, cx);
        let card = browser.bounds(cx, "sidebar-player").expect("the card");
        let [speaker, leave, camera] = ["mute", "call-hang-up", "call-camera"].map(|slot| {
            browser
                .bounds(cx, leak(format!("{key}:{slot}")))
                .unwrap_or_else(|| panic!("width {width}: {slot}"))
        });
        assert!(
            leave.origin.x >= speaker.origin.x + speaker.size.width
                && leave.origin.x + leave.size.width <= camera.origin.x,
            "width {width}: Leave Call {leave:?} overlaps the speaker {speaker:?} or camera {camera:?}"
        );
        if width == ardia_theme::layout::DEFAULT_SIDEBAR_WIDTH {
            let off_center = f32::from(leave.center().x - card.center().x).abs();
            assert!(
                off_center < 0.5,
                "Leave Call sits {off_center}pt off the card's center"
            );
        }
    }
    crate::sidebar::motion_clock::run_freely();
}

#[gpui::test]
fn a_song_in_a_tab_using_the_mic_keeps_its_playback_controls(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    call_in_background(cx, &browser, capture(false, true), song());
    let key = card_key(&browser);
    for kept in ["back", "ahead", "play:true"] {
        assert!(shown(&browser, cx, &key, kept), "a song keeps its {kept}");
    }
    for gone in ["call-microphone", "call-resting", "call-mute"] {
        assert!(!shown(&browser, cx, &key, gone), "a song has no {gone}");
    }
}

#[gpui::test]
fn a_pinned_tab_on_a_call_shows_its_mic_in_the_hover_player(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    let call = browser.new_tab(cx, "https://chat.example.com/voice");
    browser.new_tab(cx, "https://example.org/");
    browser.act(
        cx,
        Action::SetPin {
            tab: call.clone(),
            pin: Some(TabPin::TILE),
        },
    );
    browser.host.set_media_access(&call, capture(true, true));
    browser.host.set_now_playing(&call, None, now_ms());
    assert!(browser.host.shows_mini_player(&call));
    browser.settle_rows(cx);
    let tile = browser
        .bounds(cx, leak(format!("tile:{}", call.as_str())))
        .expect("the tile");
    let mut visual = gpui::VisualTestContext::from_window(browser.handle.into(), cx);
    visual.simulate_mouse_move(tile.center(), None, gpui::Modifiers::none());
    visual.run_until_parked();
    visual.simulate_mouse_move(
        tile.center() + gpui::point(gpui::px(2.), gpui::px(0.)),
        None,
        gpui::Modifiers::none(),
    );
    let mut waited = 0;
    while visual.debug_bounds("mini-player").is_none() {
        visual.executor().advance_clock(Duration::from_millis(10));
        visual.run_until_parked();
        waited += 10;
        assert!(
            waited < 3000,
            "the hover player shows once the pointer rests"
        );
    }
    let key = format!("mini:{}:{}", browser.window, call);
    for slot in ["call-microphone", "call-camera", "call-mute"] {
        assert!(
            visual.debug_bounds(leak(format!("{key}:{slot}"))).is_some(),
            "the hover player offers {slot}"
        );
    }
    let mic = visual
        .debug_bounds(leak(format!("{key}:call-microphone")))
        .expect("the mic");
    visual.simulate_click(mic.center(), gpui::Modifiers::none());
    visual.run_until_parked();
    assert!(browser.host.call_mute(&call).microphone);
}
