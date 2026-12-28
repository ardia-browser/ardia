use std::sync::Arc;

use ardia_state::TabId;
use ardia_state::windows::WindowKind;
use gpui::{
    AnyWindowHandle, Bounds, KeyDownEvent, Keystroke, Pixels, TestAppContext, VisualTestContext,
    WindowHandle, px, size,
};

use super::support::{Browser, CLICK_REACH, OpenWindow, SteppedClock, bar_open, handle_of};
use crate::little_ardia::LittleArdiaWindowView;
use crate::media::share::{AudioOffer, DisplayRequest, SharesScreen as _};
use crate::mock::{HostCall, MockUiHost};
use crate::{OpenWindowTarget, UiHost, open_little_ardia_window};

fn asks(id: &str) -> DisplayRequest {
    DisplayRequest {
        id: id.into(),
        origin: "https://meet.example".into(),
        frame_origin: "https://meet.example".into(),
        audio: Some(AudioOffer {
            tab: true,
            screen: true,
            window: Some("application".into()),
        }),
        controller: false,
    }
}

fn refused(tab: &TabId) -> HostCall {
    HostCall::AnswerDisplay {
        tab: tab.clone(),
        source: None,
        audio: false,
    }
}

fn shared(calls: &[HostCall]) -> bool {
    let shares = |call: &HostCall| matches!(call, HostCall::ShareTabWith { .. });
    calls.iter().any(shares)
}

fn below(picker: Bounds<Pixels>) -> gpui::Point<Pixels> {
    gpui::point(picker.center().x, picker.bottom() + px(20.0))
}

fn card(tab: &TabId) -> &'static str {
    Box::leak(format!("share-card:tab:{tab}").into_boxed_str())
}

fn pressed(key: &'static str) -> KeyDownEvent {
    KeyDownEvent {
        keystroke: Keystroke::parse(key).expect("a key"),
        is_held: false,
        prefer_character_input: false,
    }
}

fn taken_over_page(cx: &mut TestAppContext, window: AnyWindowHandle, key: &'static str) -> bool {
    let taken = cx.simulate_key_down_before_native_view(window, pressed(key));
    cx.run_until_parked();
    taken
}

struct Call {
    host: Arc<MockUiHost>,
    handle: WindowHandle<LittleArdiaWindowView>,
    tab: TabId,
}

impl Call {
    fn in_little_ardia(cx: &mut TestAppContext) -> Call {
        Call::open(cx, false)
    }

    fn with_the_keyboard_in_the_page(cx: &mut TestAppContext) -> Call {
        let call = Call::open(cx, true);
        call.drawn(cx, "little-ardia-card");
        call.handle.with_view(cx, |view, window, cx| {
            assert!(view.natives.focus(&call.tab, window, cx), "no page view");
        });
        assert!(call.page_has_the_keyboard(cx));
        call
    }

    fn open(cx: &mut TestAppContext, page: bool) -> Call {
        cx.update(crate::bind_global_keybindings);
        let host = MockUiHost::fresh();
        let id = host
            .open_window(WindowKind::LittleArdia, Some("https://meet.example/room"))
            .expect("a little window");
        let state = host.store().snapshot();
        let tab = state.active_tab(id.as_str()).expect("a tab").id.clone();
        if page {
            host.set_native_views(tab.clone(), Some(handle_of(0x7000)), None);
        }
        let shared: Arc<dyn UiHost> = host.clone();
        let target = OpenWindowTarget {
            window_id: id,
            ..OpenWindowTarget::default()
        };
        let handle = cx
            .update(|cx| open_little_ardia_window(shared, target, cx))
            .expect("little ardia opens")
            .downcast::<LittleArdiaWindowView>()
            .expect("a little ardia window");
        handle.with_view(cx, |_, window, _| window.activate_window());
        cx.run_until_parked();
        Call { host, handle, tab }
    }

    fn visual(&self, cx: &mut TestAppContext) -> VisualTestContext {
        VisualTestContext::from_window(self.handle.into(), cx)
    }

    fn bounds(&self, cx: &mut TestAppContext, selector: &'static str) -> Option<Bounds<Pixels>> {
        let mut visual = self.visual(cx);
        visual.run_until_parked();
        visual.debug_bounds(selector)
    }

    fn drawn(&self, cx: &mut TestAppContext, selector: &'static str) -> Bounds<Pixels> {
        self.bounds(cx, selector)
            .unwrap_or_else(|| panic!("{selector} isn't on screen in Little Ardia"))
    }

    fn click(&self, cx: &mut TestAppContext, selector: &'static str) {
        cx.executor().advance_clock(CLICK_REACH);
        let at = self.drawn(cx, selector).center();
        let mut visual = self.visual(cx);
        visual.simulate_click(at, gpui::Modifiers::none());
        visual.run_until_parked();
    }

    fn page_has_the_keyboard(&self, cx: &mut TestAppContext) -> bool {
        self.handle
            .with_view(cx, |view, window, cx| view.natives.holds_focus(window, cx))
    }

    fn closes(&self) -> usize {
        let calls = self.host.calls();
        let closes = |call: &&HostCall| matches!(call, HostCall::CloseWindow(_));
        calls.iter().filter(closes).count()
    }
}

#[gpui::test]
fn a_page_in_little_ardia_that_asks_to_share_gets_the_picker_at_once(cx: &mut TestAppContext) {
    let call = Call::in_little_ardia(cx);
    assert!(call.bounds(cx, "share-picker").is_none());
    call.host.set_display_request(&call.tab, asks("cancelled"));
    cx.run_until_parked();
    let card = call.drawn(cx, "little-ardia-card");
    let picker = call.drawn(cx, "share-picker");
    assert!(
        picker.left() >= card.left()
            && picker.right() <= card.right()
            && picker.top() >= card.top()
            && picker.bottom() <= card.bottom(),
        "{picker:?} in {card:?}"
    );
    call.click(cx, "share-cancel");
    assert!(call.host.calls().contains(&refused(&call.tab)));
    assert!(call.bounds(cx, "share-picker").is_none());

    call.host.set_display_request(&call.tab, asks("shared"));
    call.click(cx, "share-confirm");
    assert!(call.host.calls().contains(&HostCall::ShareTabWith {
        tab: call.tab.clone(),
        shared: call.tab.clone(),
        audio: true,
    }));
    assert!(call.bounds(cx, "share-picker").is_none());
}

#[gpui::test]
fn the_picker_goes_when_the_page_takes_its_request_back(cx: &mut TestAppContext) {
    let call = Call::in_little_ardia(cx);
    call.host.set_display_request(&call.tab, asks("gone"));
    assert!(call.bounds(cx, "share-picker").is_some());
    call.host
        .screen_share_command(crate::host::ScreenShareCommand::AnswerRequest {
            tab: call.tab.clone(),
            request: "gone".into(),
            source: None,
            audio: false,
        });
    call.host.signal().emit(crate::host_data::HostTopics::PAGE);
    assert!(call.bounds(cx, "share-picker").is_none());
}

#[gpui::test]
fn escape_in_little_ardia_refuses_the_request_and_only_then_closes_the_call(
    cx: &mut TestAppContext,
) {
    let _clock = SteppedClock::start();
    let call = Call::in_little_ardia(cx);
    call.host.set_display_request(&call.tab, asks("escaped"));
    assert!(call.bounds(cx, "share-picker").is_some());
    cx.simulate_keystrokes(call.handle.into(), "escape");
    cx.run_until_parked();
    assert!(call.host.calls().contains(&refused(&call.tab)));
    assert_eq!(call.closes(), 0, "Escape closed the call with its picker");
    assert!(call.bounds(cx, "share-picker").is_none());
    cx.simulate_keystrokes(call.handle.into(), "escape");
    cx.run_until_parked();
    assert_eq!(call.closes(), 1);
}

#[gpui::test]
fn enter_in_little_ardia_shares_only_after_a_press_in_the_picker(cx: &mut TestAppContext) {
    let call = Call::in_little_ardia(cx);
    call.host.set_display_request(&call.tab, asks("entered"));
    assert!(call.bounds(cx, "share-picker").is_some());
    for key in ["right", "enter"] {
        cx.simulate_keystrokes(call.handle.into(), key);
        cx.run_until_parked();
        assert!(!shared(&call.host.calls()), "{key} was no consent");
    }
    call.click(cx, card(&call.tab));
    for key in [
        "cmd-enter",
        "ctrl-enter",
        "alt-enter",
        "shift-enter",
        "enter",
    ] {
        assert!(!shared(&call.host.calls()), "before {key}");
        cx.simulate_keystrokes(call.handle.into(), key);
        cx.run_until_parked();
    }
    assert!(shared(&call.host.calls()));
}

#[gpui::test]
fn cancel_and_share_stay_in_reach_in_the_smallest_little_ardia(cx: &mut TestAppContext) {
    let call = Call::in_little_ardia(cx);
    call.host.set_display_request(&call.tab, asks("small"));
    let largest = ardia_state::settings::INTERFACE_SCALE_MAX;
    let [width, short] = ardia_theme::layout::LITTLE_ARDIA_MIN_SIZE;
    for (scale, height) in [
        (1.0, 700.0),
        (largest, 700.0),
        (1.0, short),
        (largest, short),
    ] {
        call.host.dispatch(ardia_state::Action::UpdateSettings {
            patch: ardia_state::settings::SettingsPatch::new()
                .set("interfaceScale", serde_json::json!(scale)),
            from_sync: false,
        });
        let visual = call.visual(cx);
        visual.simulate_resize(size(px(width), px(height)));
        visual.run_until_parked();
        let card = call.drawn(cx, "little-ardia-card");
        for button in ["share-cancel", "share-confirm"] {
            let bounds = call.drawn(cx, button);
            assert!(
                bounds.top() >= card.top()
                    && bounds.bottom() <= card.bottom()
                    && bounds.left() >= card.left()
                    && bounds.right() <= card.right(),
                "{button} at scale {scale}, {height} high: {bounds:?} in {card:?}"
            );
        }
    }
    let source = card(&call.tab);
    let list = call.drawn(cx, "share-picker").center();
    call.visual(cx).simulate_event(gpui::ScrollEvent {
        position: list,
        delta: gpui::ScrollDelta::Pixels(gpui::point(px(0.0), px(-2000.0))),
        ..Default::default()
    });
    let end = call.drawn(cx, source).bottom();
    let cancel = call.drawn(cx, "share-cancel").top();
    assert!(
        end <= cancel,
        "the source ends at {end:?}, under {cancel:?}"
    );
    call.click(cx, "share-cancel");
    assert!(call.host.calls().contains(&refused(&call.tab)));
}

#[gpui::test]
fn a_page_in_peek_that_asks_to_share_gets_the_picker(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    let source = browser.active();
    browser.open_peek(cx, "https://meet.example/room", Some(source.clone()));
    browser.open_peek_fully(cx);
    let state = browser.state();
    let peek = state
        .shown_peek(browser.window.as_str())
        .expect("a peek")
        .tab_id
        .clone();
    assert_ne!(peek, source);
    browser.host.set_display_request(&peek, asks("clicked"));
    browser.redraw(cx);
    assert!(browser.bounds(cx, "share-picker").is_some());
    browser.click(cx, "share-cancel");
    assert!(browser.host.calls().contains(&refused(&peek)));
    browser.redraw(cx);
    assert!(browser.bounds(cx, "share-picker").is_none());

    browser.host.take_calls();
    browser.host.set_display_request(&peek, asks("escaped"));
    browser.redraw(cx);
    browser.keys(cx, "escape");
    assert!(browser.host.calls().contains(&refused(&peek)));
    assert!(
        browser
            .state()
            .shown_peek(browser.window.as_str())
            .is_some(),
        "Escape closed the Peek with its picker"
    );
}

#[gpui::test]
fn escape_over_the_page_in_little_ardia_refuses_and_then_belongs_to_the_page(
    cx: &mut TestAppContext,
) {
    let call = Call::with_the_keyboard_in_the_page(cx);
    assert!(!taken_over_page(cx, call.handle.into(), "escape"));
    call.host.set_display_request(&call.tab, asks("escaped"));
    assert!(call.bounds(cx, "share-picker").is_some());
    assert!(taken_over_page(cx, call.handle.into(), "escape"));
    assert!(call.host.calls().contains(&refused(&call.tab)));
    assert_eq!(call.closes(), 0);
    assert!(call.bounds(cx, "share-picker").is_none());
    assert!(!taken_over_page(cx, call.handle.into(), "escape"));
}

#[gpui::test]
fn enter_shares_over_the_page_only_after_a_press_in_the_picker(cx: &mut TestAppContext) {
    let call = Call::with_the_keyboard_in_the_page(cx);
    call.host.set_display_request(&call.tab, asks("entered"));
    assert!(call.bounds(cx, "share-picker").is_some());
    let window: AnyWindowHandle = call.handle.into();
    for key in ["enter", "right", "a"] {
        assert!(!taken_over_page(cx, window, key), "{key} is for the page");
    }
    call.click(cx, card(&call.tab));
    assert!(call.page_has_the_keyboard(cx));
    assert!(taken_over_page(cx, window, "right"));
    assert!(!taken_over_page(cx, window, "a"));
    assert!(!taken_over_page(cx, window, "cmd-enter"));

    let picker = call.drawn(cx, "share-picker");
    let mut visual = call.visual(cx);
    visual.simulate_click(below(picker), gpui::Modifiers::none());
    assert!(!taken_over_page(cx, window, "enter"));

    cx.simulate_keystrokes(window, "enter");
    cx.run_until_parked();
    assert!(!shared(&call.host.calls()));

    call.click(cx, card(&call.tab));
    assert!(taken_over_page(cx, window, "enter"));
    assert!(shared(&call.host.calls()));
}

#[gpui::test]
fn escape_and_enter_over_a_peek_page_answer_its_picker(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    let source = browser.active();
    browser.open_peek(cx, "https://meet.example/room", Some(source));
    browser.open_peek_fully(cx);
    let shown = |browser: &Browser| {
        let state = browser.state();
        let peek = state.shown_peek(browser.window.as_str());
        peek.map(|peek| peek.tab_id.clone())
    };
    let peek = shown(&browser).expect("a peek");
    let page = Some(handle_of(0x8000));
    browser.host.set_native_views(peek.clone(), page, None);
    browser.redraw(cx);
    browser.update(cx, |view, window, cx| {
        assert!(view.natives.focus(&peek, window, cx), "no page view");
    });
    browser.host.set_display_request(&peek, asks("escaped"));
    browser.redraw(cx);
    let window: AnyWindowHandle = browser.handle.into();
    assert!(!taken_over_page(cx, window, "enter"));
    browser.keys(cx, "enter");
    assert!(
        !shared(&browser.host.calls()),
        "the page left Return unused"
    );
    assert!(taken_over_page(cx, window, "escape"));
    assert!(browser.host.calls().contains(&refused(&peek)));
    assert_eq!(shown(&browser), Some(peek.clone()));

    browser.host.set_display_request(&peek, asks("shared"));
    browser.redraw(cx);
    browser.click(cx, card(&peek));
    let picker = browser.drawn(cx, "share-picker");
    browser.click_at(cx, below(picker));
    assert!(!taken_over_page(cx, window, "enter"));
    browser.click(cx, card(&peek));
    assert!(!shared(&browser.host.calls()));
    assert!(taken_over_page(cx, window, "enter"));
    assert!(shared(&browser.host.calls()));
}

#[gpui::test]
fn the_command_bar_keeps_its_keys_while_a_page_asks_to_share(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    let tab = browser.new_tab(cx, "https://meet.example/room");
    browser
        .host
        .set_display_request(&tab, asks("behind-the-bar"));
    browser.redraw(cx);
    assert!(browser.bounds(cx, "share-picker").is_some());
    browser.click(cx, card(&tab));
    browser.keys(cx, "cmd-l");
    assert!(bar_open(&browser, cx));
    for key in ["enter", "escape"] {
        assert!(!taken_over_page(cx, browser.handle.into(), key), "{key}");
        browser.update(cx, |view, window, cx| {
            view.share_picker_takes_key(&pressed(key), window, cx);
        });
    }
    let calls = browser.host.calls();
    assert!(!calls.contains(&refused(&tab)) && !shared(&calls));
    browser.keys(cx, "escape");
    assert!(!bar_open(&browser, cx));
    assert!(!browser.host.calls().contains(&refused(&tab)));
    browser.keys(cx, "escape");
    assert!(browser.host.calls().contains(&refused(&tab)));
}

#[gpui::test]
fn find_keeps_enter_even_after_a_press_in_the_picker(cx: &mut TestAppContext) {
    let call = Call::in_little_ardia(cx);
    call.host.set_display_request(&call.tab, asks("finding"));
    call.click(cx, card(&call.tab));
    call.handle.with_view(cx, |view, window, cx| {
        view.find(crate::msg::FindMsg::Open, window, cx);
    });
    cx.run_until_parked();
    let typing = call.handle.with_view(cx, |view, window, cx| {
        let field = gpui::Focusable::focus_handle(&view.find.input, cx);
        field.is_focused(window)
    });
    assert!(typing && call.bounds(cx, "share-picker").is_some());
    cx.simulate_keystrokes(call.handle.into(), "enter");
    cx.run_until_parked();
    assert!(!shared(&call.host.calls()));
}
