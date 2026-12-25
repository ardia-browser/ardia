use ardia_state::Action;
use gpui::{TestAppContext, point, px};

use super::support::{Browser, setting};
use crate::content::peek_cover::around;
use crate::host::UiHost;
use crate::host_data::ExtensionItem;
use crate::mock::HostCall;
use crate::window::layout::Rect;

fn pinned(id: &str, at: u32) -> ExtensionItem {
    ExtensionItem {
        id: id.into(),
        name: id.into(),
        enabled: true,
        pinned: true,
        pinned_index: Some(at),
        has_action: true,
        ..ExtensionItem::default()
    }
}

fn browser_with_a_peek(cx: &mut TestAppContext) -> Browser {
    let browser = Browser::open_with(cx, |host| {
        host.set_extensions(vec![pinned("first", 0), pinned("second", 1)]);
    });
    browser.new_tab(cx, "https://page.example/");
    setting(&browser, cx, "addressBarButtons", "always");
    open_peek(&browser, cx);
    browser
}

fn open_peek(browser: &Browser, cx: &mut TestAppContext) {
    browser
        .host
        .store()
        .dispatch(Action::OpenPeek {
            window: browser.window.clone(),
            url: "https://peek.example/".into(),
            source: Some(browser.active()),
        })
        .expect("the peek opens");
    browser.redraw(cx);
    browser.open_peek_fully(cx);
    browser.redraw(cx);
}

fn peeking(browser: &Browser) -> bool {
    browser
        .state()
        .shown_peek(browser.window.as_str())
        .is_some()
}

fn clicked(browser: &Browser) -> Vec<String> {
    browser
        .host
        .calls()
        .into_iter()
        .filter_map(|call| match call {
            HostCall::Extension { extension, .. } => Some(extension),
            _ => None,
        })
        .collect()
}

#[gpui::test]
fn an_extension_button_works_under_the_dim_and_keeps_the_peek_open(cx: &mut TestAppContext) {
    let browser = browser_with_a_peek(cx);
    let scrim = browser.drawn(cx, "peek-scrim");
    for (id, selector) in [
        ("first", "toolbar-action:first"),
        ("second", "toolbar-action:second"),
    ] {
        let button = browser.drawn(cx, selector);
        assert!(
            scrim.contains(&button.center()),
            "{id} sits under the dim: {button:?} in {scrim:?}"
        );
        browser.click_at(cx, button.center());
        assert_eq!(clicked(&browser).last().map(String::as_str), Some(id));
        browser.redraw(cx);
        cx.run_until_parked();
        assert!(peeking(&browser), "a click on {id} leaves the peek open");
    }
}

#[gpui::test]
fn the_dim_beside_the_extension_buttons_still_closes_the_peek(cx: &mut TestAppContext) {
    for which in 0..3 {
        let browser = browser_with_a_peek(cx);
        let scrim = browser.drawn(cx, "peek-scrim");
        let button = browser.drawn(cx, "toolbar-action:first");
        let at = match which {
            0 => scrim.origin + point(px(4.), px(4.)),
            1 => point(button.center().x, button.top() - px(3.)),
            _ => point(scrim.left() + px(4.), scrim.bottom() - px(4.)),
        };
        assert!(scrim.contains(&at), "{at:?} is on the dim");
        browser.click_at(cx, at);
        browser.settle_peek(cx);
        assert!(!peeking(&browser), "the dim at {at:?} closes the peek");
        assert!(clicked(&browser).is_empty());
    }
}

#[gpui::test]
fn no_gap_is_left_in_the_dim_where_the_buttons_used_to_be(cx: &mut TestAppContext) {
    let browser = browser_with_a_peek(cx);
    let was = browser.drawn(cx, "toolbar-action:first").center();
    browser.host.set_extensions(Vec::new());
    browser.redraw(cx);
    browser.redraw(cx);
    assert!(browser.bounds(cx, "toolbar-action:first").is_none());
    browser.click_at(cx, was);
    browser.settle_peek(cx);
    assert!(!peeking(&browser));
}

#[test]
fn the_pieces_around_the_buttons_cover_everything_but_them() {
    let band = Rect::new(0., 0., 12., 4.);
    let spots = [
        Rect::new(8., 1., 2., 2.),
        Rect::new(5., 1., 2., 2.),
        Rect::new(-3., -1., 5., 3.),
        Rect::new(20., 1., 2., 2.),
        Rect::new(8., 1., 2., 2.),
        Rect::new(3., 2., 0., 1.),
    ];
    for chosen in 0..1_u32 << spots.len() {
        let holes: Vec<Rect> = spots
            .iter()
            .enumerate()
            .filter(|(at, _)| chosen & (1 << at) != 0)
            .map(|(_, hole)| *hole)
            .collect();
        let pieces = around(band, &holes);
        for column in 0..12 {
            for row in 0..4 {
                let (x, y) = (column as f32 + 0.5, row as f32 + 0.5);
                let covering = pieces.iter().filter(|piece| piece.contains(x, y)).count();
                let open = holes.iter().any(|hole| hole.contains(x, y));
                assert_eq!(covering, usize::from(!open), "{x}, {y} with {holes:?}");
            }
        }
    }
}
