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

fn press(browser: &Browser, cx: &mut TestAppContext, at: gpui::Point<gpui::Pixels>) {
    let mut visual = browser.visual(cx);
    visual.simulate_event(gpui::MouseDownEvent {
        button: gpui::MouseButton::Left,
        position: at,
        modifiers: gpui::Modifiers::none(),
        click_count: 1,
        first_mouse: false,
    });
    visual.simulate_event(gpui::MouseUpEvent {
        button: gpui::MouseButton::Left,
        position: at,
        modifiers: gpui::Modifiers::none(),
        click_count: 1,
    });
    visual.run_until_parked();
}

#[gpui::test]
fn the_buttons_keep_working_when_a_background_tab_changes(cx: &mut TestAppContext) {
    let browser = Browser::open_with(cx, |host| {
        host.set_extensions(vec![pinned("first", 0), pinned("second", 1)]);
    });
    let background = browser.new_tab(cx, "https://mail.example/");
    browser.new_tab(cx, "https://page.example/");
    setting(&browser, cx, "addressBarButtons", "always");
    open_peek(&browser, cx);
    cx.run_until_parked();
    let button = browser.drawn(cx, "toolbar-action:first").center();
    let drawn = browser.view(cx, |view| view.root_renders());
    browser.update_page(
        cx,
        &background,
        ardia_state::actions::PageUpdate {
            title: Some("Inbox (3)".into()),
            ..ardia_state::actions::PageUpdate::default()
        },
    );
    cx.run_until_parked();
    assert!(
        browser.view(cx, |view| view.root_renders()) > drawn,
        "the new title draws the window again"
    );
    press(&browser, cx, button);
    assert_eq!(clicked(&browser), ["first"]);
    assert!(peeking(&browser));
}

#[gpui::test]
fn the_buttons_wait_until_the_peek_has_come_to_rest(cx: &mut TestAppContext) {
    use crate::content::peek_motion::PeekPhase;
    use crate::content::peek_overlay::LEAST_SHOWN_OPACITY;
    use crate::sidebar::motion_clock;
    cx.update(|cx| cx.set_reduce_motion(true));
    let browser = Browser::open_with(cx, |host| {
        host.set_extensions(vec![pinned("first", 0), pinned("second", 1)]);
    });
    browser.new_tab(cx, "https://page.example/");
    setting(&browser, cx, "addressBarButtons", "always");
    browser.redraw(cx);
    let button = browser.drawn(cx, "toolbar-action:first").center();
    let until = |cx: &mut TestAppContext, wanted: PeekPhase| {
        for _ in 0..400 {
            motion_clock::advance(std::time::Duration::from_millis(4));
            browser.redraw(cx);
            let (phase, dimmed) = browser.view(cx, |view| {
                (
                    view.peek_motion.motion().phase(),
                    view.peek_motion.frame().is_some_and(|frame| {
                        frame.mesh.is_none() && frame.scrim_alpha >= LEAST_SHOWN_OPACITY
                    }),
                )
            });
            if phase == wanted && dimmed {
                return;
            }
        }
        panic!("the peek never drew a dimmed frame while {wanted:?}");
    };
    motion_clock::step_by_hand();
    browser
        .host
        .store()
        .dispatch(Action::OpenPeek {
            window: browser.window.clone(),
            url: "https://peek.example/".into(),
            source: Some(browser.active()),
        })
        .expect("the peek opens");
    until(cx, PeekPhase::Entering);
    press(&browser, cx, button);
    assert!(clicked(&browser).is_empty(), "not while it opens");
    until(cx, PeekPhase::Closing);
    press(&browser, cx, button);
    assert!(clicked(&browser).is_empty(), "not while it closes");
    motion_clock::run_freely();
}

#[gpui::test]
fn removing_every_extension_forgets_where_its_buttons_were(cx: &mut TestAppContext) {
    use crate::content::toolbar_extensions::take_drawn_buttons;
    let browser = Browser::open_with(cx, |host| {
        host.set_extensions(vec![pinned("first", 0), pinned("second", 1)]);
    });
    browser.new_tab(cx, "https://page.example/");
    setting(&browser, cx, "addressBarButtons", "always");
    browser.redraw(cx);
    assert!(take_drawn_buttons(&browser.window).len() >= 2);
    browser.redraw(cx);
    browser.host.set_extensions(Vec::new());
    browser.redraw(cx);
    assert!(browser.bounds(cx, "toolbar-action:first").is_none());
    assert!(take_drawn_buttons(&browser.window).is_empty());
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
