use gpui::{Bounds, Pixels, TestAppContext, px};
use state::TabId;
use state::model::{TabPin, TileFolder};
use state::settings::SettingsPatch;

use super::support::{Browser, SteppedClock, tab_selector as selector};
use super::tab_speaker::{audible, quiet, step};
use crate::mock::HostCall;
use crate::scale::px as points;
use crate::sidebar::row_look::{
    CLOSE_BOX, TILE_JOINED_SHIFT, TILE_JOINED_TRIM, TILE_STATUS_BOX, TILE_STATUS_INSET,
    speaker_seat,
};
use crate::sidebar::tab_badge_motion::{self, BADGE_MS};
use crate::sidebar::tab_row::{STATUS_GAP, STATUS_GLYPH_FRAME};

fn close_to(a: Pixels, b: Pixels) -> bool {
    (f32::from(a) - f32::from(b)).abs() < 0.5
}

fn pip(browser: &Browser, cx: &mut TestAppContext, tab: &TabId, open: bool) {
    browser.host.set_media_pip_open(tab, open);
    browser.redraw(cx);
    step(browser, cx, BADGE_MS + 1);
}

fn sound(browser: &Browser, cx: &mut TestAppContext, tab: &TabId) {
    audible(browser, cx, tab);
    step(browser, cx, BADGE_MS + 1);
}

fn silence(browser: &Browser, cx: &mut TestAppContext, tab: &TabId) {
    quiet(browser, cx, tab);
    step(browser, cx, BADGE_MS + 1);
}

fn muted(browser: &Browser, tab: &TabId) -> bool {
    browser.state().tab(tab.as_str()).expect("open").muted
}

fn sent(browser: &Browser, wanted: &HostCall) -> usize {
    browser
        .host
        .calls()
        .iter()
        .filter(|call| *call == wanted)
        .count()
}

fn labels(browser: &Browser, cx: &mut TestAppContext) -> Vec<String> {
    super::a11y_scenes::tree(cx, browser.handle.into())
        .into_iter()
        .filter(|node| node.presses)
        .map(|node| node.label)
        .collect()
}

fn background_tab(browser: &Browser, cx: &mut TestAppContext) -> (TabId, TabId) {
    let playing = browser.active();
    let shown = browser.new_tab(cx, "https://example.net/");
    browser.settle_rows(cx);
    (playing, shown)
}

#[gpui::test]
fn a_row_with_only_sound_or_only_pip_keeps_its_single_icon(cx: &mut TestAppContext) {
    let _clock = SteppedClock::start();
    let browser = Browser::open(cx);
    let (tab, _) = background_tab(&browser, cx);
    let (media, speaker, exit) = (
        selector("row-media", &tab),
        selector("row-mute", &tab),
        selector("row-pip", &tab),
    );
    assert!(browser.bounds(cx, media).is_none());

    sound(&browser, cx, &tab);
    assert!(browser.bounds(cx, exit).is_none());
    assert_eq!(browser.drawn(cx, media), browser.drawn(cx, speaker));
    assert!(close_to(
        browser.drawn(cx, speaker).size.width,
        points(CLOSE_BOX)
    ));

    silence(&browser, cx, &tab);
    pip(&browser, cx, &tab, true);
    assert!(browser.bounds(cx, speaker).is_none());
    assert_eq!(browser.drawn(cx, media), browser.drawn(cx, exit));
    assert!(close_to(
        browser.drawn(cx, exit).size.width,
        points(STATUS_GLYPH_FRAME.0)
    ));

    pip(&browser, cx, &tab, false);
    assert!(browser.bounds(cx, media).is_none());
}

#[gpui::test]
fn a_row_joins_sound_and_pip_and_each_half_keeps_its_own_press(cx: &mut TestAppContext) {
    let _clock = SteppedClock::start();
    let browser = Browser::open(cx);
    let (tab, shown) = background_tab(&browser, cx);
    sound(&browser, cx, &tab);
    pip(&browser, cx, &tab, true);
    let media = browser.drawn(cx, selector("row-media", &tab));
    let exit = browser.drawn(cx, selector("row-pip", &tab));
    let speaker = browser.drawn(cx, selector("row-mute", &tab));
    assert!(close_to(exit.right(), speaker.left()), "the halves touch");
    assert!(close_to(media.left(), exit.left()) && close_to(media.right(), speaker.right()));
    assert!(close_to(exit.size.height, speaker.size.height));
    assert!(close_to(speaker.size.width, points(CLOSE_BOX)));
    assert!(
        media.size.width < points(STATUS_GLYPH_FRAME.0 + STATUS_GAP + CLOSE_BOX),
        "the pair is narrower than two separate icons"
    );
    let spoken = labels(&browser, cx);
    for label in ["Exit Picture in Picture", "Mute Tab"] {
        assert!(spoken.iter().any(|name| name == label), "{label}");
    }

    browser.click_at(cx, exit.center());
    assert_eq!(sent(&browser, &HostCall::Pip(tab.clone())), 1);
    assert!(!muted(&browser, &tab), "Exit PiP does not mute");

    browser.click_at(cx, speaker.center());
    assert!(muted(&browser, &tab));
    assert_eq!(
        sent(&browser, &HostCall::Pip(tab.clone())),
        1,
        "muting leaves PiP alone"
    );
    assert_eq!(browser.active(), shown, "neither half selects the tab");
}

#[gpui::test]
fn a_muted_quiet_row_stays_joined_to_pip_and_unmutes(cx: &mut TestAppContext) {
    let _clock = SteppedClock::start();
    let browser = Browser::open(cx);
    let (tab, _) = background_tab(&browser, cx);
    sound(&browser, cx, &tab);
    pip(&browser, cx, &tab, true);
    let joined = browser.drawn(cx, selector("row-media", &tab));
    browser.click(cx, selector("row-mute", &tab));
    silence(&browser, cx, &tab);
    assert!(muted(&browser, &tab));
    assert_eq!(browser.drawn(cx, selector("row-media", &tab)), joined);
    assert!(
        labels(&browser, cx)
            .iter()
            .any(|label| label == "Unmute Tab")
    );
    browser.click(cx, selector("row-mute", &tab));
    step(&browser, cx, BADGE_MS + 1);
    assert!(!muted(&browser, &tab));
    assert!(browser.bounds(cx, selector("row-mute", &tab)).is_none());
    assert_eq!(
        browser.drawn(cx, selector("row-media", &tab)),
        browser.drawn(cx, selector("row-pip", &tab)),
        "PiP alone goes back to its single icon"
    );
}

#[gpui::test]
fn sound_joining_and_leaving_pip_moves_the_row_without_a_jump(cx: &mut TestAppContext) {
    let _clock = SteppedClock::start();
    let browser = Browser::open(cx);
    let (tab, _) = background_tab(&browser, cx);
    pip(&browser, cx, &tab, true);
    let media = selector("row-media", &tab);
    let mut last = browser.drawn(cx, media).size.width;
    let alone = last;
    audible(&browser, cx, &tab);
    for _ in 0..BADGE_MS {
        let width = browser.drawn(cx, media).size.width;
        assert!(width >= last - px(0.5) && width - last < px(4.0));
        last = width;
        step(&browser, cx, 1);
    }
    quiet(&browser, cx, &tab);
    for _ in 0..BADGE_MS {
        let width = browser.drawn(cx, media).size.width;
        assert!(width <= last + px(0.5) && last - width < px(4.0));
        last = width;
        step(&browser, cx, 1);
    }
    step(&browser, cx, 1);
    assert!(close_to(browser.drawn(cx, media).size.width, alone));
}

fn tile_joins_sound_to_pip(cx: &mut TestAppContext, folder: bool) {
    let _clock = SteppedClock::start();
    let browser = Browser::open(cx);
    browser.patch(cx, SettingsPatch::new().set("showTopAppBadges", true));
    let tab = browser.active();
    let shown = browser.new_tab(cx, "https://example.net/");
    if folder {
        let sibling = browser.new_tab(cx, "https://video.example/");
        browser.pin_tabs(
            cx,
            vec![tab.clone(), sibling],
            Some(TabPin::Tile {
                folder: Some(TileFolder {
                    id: "media-folder".into(),
                    name: "Media".into(),
                    renamed_at: None,
                }),
            }),
        );
        browser.activate_tab(cx, &tab);
    } else {
        browser.set_pin(cx, &tab, Some(TabPin::TILE));
        browser.activate_tab(cx, &shown);
    }
    browser.settle_rows(cx);
    let active = browser.active();
    let (speaker, show, media) = (
        selector("tile-mute", &tab),
        selector("tile-pip", &tab),
        selector("tile-media", &tab),
    );
    sound(&browser, cx, &tab);
    let alone = browser.drawn(cx, speaker);
    assert!(browser.bounds(cx, media).is_none());
    silence(&browser, cx, &tab);
    pip(&browser, cx, &tab, true);
    let resting = browser.drawn(cx, show);
    assert!(browser.bounds(cx, media).is_none());

    sound(&browser, cx, &tab);
    let wash: Bounds<Pixels> = browser.drawn(cx, media);
    let sound_half = browser.drawn(cx, speaker);
    let show_half = browser.drawn(cx, show);
    assert_eq!(show_half.top(), resting.top(), "PiP keeps its height");
    assert!(close_to(
        resting.left() - show_half.left(),
        points(TILE_JOINED_SHIFT)
    ));
    let pair = show_half.union(&sound_half);
    assert!(close_to(
        pair.size.height,
        show_half.size.height + sound_half.size.height
    ));
    assert!(close_to(wash.top(), pair.top()) && close_to(wash.bottom(), pair.bottom()));
    assert!(close_to(wash.center().x, pair.center().x), "one wash");
    let tile = browser.drawn(cx, selector("tile", &tab));
    assert!(
        wash.top() - tile.top() >= points(TILE_STATUS_INSET.1) - px(0.5)
            && tile.bottom() - wash.bottom() >= points(TILE_STATUS_INSET.1) - px(0.5)
    );
    if folder {
        assert!(!wash.intersects(&browser.drawn(cx, "folder-badge")));
    }

    browser.click_at(cx, show_half.center());
    assert_eq!(sent(&browser, &HostCall::EnterPip(tab.clone())), 1);
    assert!(!muted(&browser, &tab));
    browser.click_at(cx, sound_half.center());
    assert!(muted(&browser, &tab));
    assert_eq!(sent(&browser, &HostCall::EnterPip(tab.clone())), 1);
    assert_eq!(browser.active(), active);

    pip(&browser, cx, &tab, false);
    assert!(browser.bounds(cx, media).is_none());
    assert_eq!(
        browser.drawn(cx, speaker),
        alone,
        "sound returns to its corner"
    );
}

#[gpui::test]
fn a_top_app_tile_joins_sound_to_pip(cx: &mut TestAppContext) {
    tile_joins_sound_to_pip(cx, false);
}

#[gpui::test]
fn a_top_app_folder_tile_joins_sound_to_pip(cx: &mut TestAppContext) {
    tile_joins_sound_to_pip(cx, true);
}

#[gpui::test]
fn a_tiles_speaker_changes_seats_only_while_it_is_faded_out(cx: &mut TestAppContext) {
    let _clock = SteppedClock::start();
    let browser = Browser::open(cx);
    browser.patch(cx, SettingsPatch::new().set("showTopAppBadges", true));
    let tab = browser.active();
    browser.set_pin(cx, &tab, Some(TabPin::TILE));
    browser.new_tab(cx, "https://example.net/");
    browser.settle_rows(cx);
    sound(&browser, cx, &tab);
    let speaker = selector("tile-mute", &tab);
    for open in [true, false] {
        browser.host.set_media_pip_open(&tab, open);
        browser.redraw(cx);
        let mut last = browser.drawn(cx, speaker);
        let mut moves = 0;
        for _ in 0..=BADGE_MS {
            step(&browser, cx, 1);
            let now = browser.drawn(cx, speaker);
            if now != last {
                let frame = tab_badge_motion::pip(browser.window.as_str(), &tab, open);
                let shown = speaker_seat(frame.presence).presence;
                assert!(shown < 0.1, "open {open}: moved at opacity {shown}");
                moves += 1;
            }
            last = now;
        }
        assert_eq!(moves, 1, "open {open}: one move");
    }
    assert_eq!(speaker_seat(0.0).presence, 1.0);
    assert_eq!(speaker_seat(1.0).presence, 1.0);
}

#[test]
fn the_joined_tile_wash_clears_the_favicon_on_the_narrowest_tile() {
    let wash_right = TILE_STATUS_INSET.0 - TILE_JOINED_SHIFT + TILE_STATUS_BOX.0 - TILE_JOINED_TRIM;
    let favicon_left =
        (crate::sidebar::pinned_grid::MIN_TILE - theme::layout::sidebar::ROW_FAVICON) / 2.0;
    assert!(favicon_left - wash_right >= theme::tokens::space::XXS);
}
