use gpui::{TestAppContext, px, size};

use super::support::Browser;
use crate::mock::HostCall;
use crate::window::page_overlays::{HandoffCard, PageOverlay};

fn card(id: &str) -> PageOverlay {
    PageOverlay {
        handoff: Some(HandoffCard {
            id: id.into(),
            site: "bank.example".into(),
            reason: "Solve the CAPTCHA".into(),
            hint: Some("when your account opens".into()),
        }),
        ..Default::default()
    }
}

#[gpui::test]
fn a_handoff_card_names_the_site_and_answers_done_and_cancel(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    let tab = browser.active();
    browser.host.set_page_overlay(tab.clone(), card("h1"));
    browser.redraw(cx);
    assert!(
        browser.bounds(cx, "handoff-card").is_some(),
        "the card shows over the page"
    );
    assert!(browser.bounds(cx, "handoff-site").is_some());
    assert!(browser.bounds(cx, "handoff-reason").is_some());
    assert!(browser.bounds(cx, "handoff-hint").is_some());
    let cancel = browser.bounds(cx, "handoff-cancel").expect("cancel");
    let done = browser.bounds(cx, "handoff-done").expect("done");
    assert!(cancel.right() < done.left(), "Cancel sits before Done");

    browser.click(cx, "handoff-done");
    assert!(browser.host.calls().iter().any(|call| matches!(
        call,
        HostCall::AnswerHandoff { tab: answered, id, done: true }
            if *answered == tab && id == "h1"
    )));

    browser.host.set_page_overlay(tab.clone(), card("h2"));
    browser.redraw(cx);
    browser.click(cx, "handoff-cancel");
    assert!(browser.host.calls().iter().any(|call| matches!(
        call,
        HostCall::AnswerHandoff { tab: answered, id, done: false }
            if *answered == tab && id == "h2"
    )));
}

#[gpui::test]
fn a_handoff_card_keeps_its_buttons_inside_a_narrow_pane(cx: &mut TestAppContext) {
    use gpui::VisualTestContext;
    let browser = Browser::open(cx);
    let tab = browser.active();
    browser.host.set_page_overlay(tab, card("h1"));
    VisualTestContext::from_window(browser.handle.into(), cx)
        .simulate_resize(size(px(520.0), px(600.0)));
    browser.redraw(cx);
    let window = browser
        .handle
        .update(cx, |_, window, _| window.viewport_size())
        .expect("the window is open");
    let card = browser.bounds(cx, "handoff-card").expect("the card shows");
    let done = browser.bounds(cx, "handoff-done").expect("done");
    assert!(card.left() >= px(0.0), "the card starts inside the pane");
    assert!(
        card.right() <= window.width,
        "the card ends inside the pane: {card:?} in {window:?}"
    );
    assert!(done.right() <= card.right(), "Done stays inside the card");
}
