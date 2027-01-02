use gpui::{Focusable, TestAppContext};
use state::Action;
use state::settings::SettingsPatch;
use state::shortcuts::{Platform, Shortcut};

use super::support::{Browser, SteppedClock, settle};
use crate::host::UiHost as _;
use crate::omnibox::frame::Variant;
use crate::omnibox::row_actions::{RowAction, RowActionsMsg};
use crate::omnibox::{PanelKey, PanelMsg};
use crate::primitives::text_input::PasteboardLater;

fn rebind(browser: &Browser, cx: &mut TestAppContext, id: &str, glyphs: Option<&str>) {
    browser.act(
        cx,
        Action::SetShortcut {
            id: id.to_owned(),
            shortcut: glyphs.map(|glyphs| Shortcut::parse_glyphs(glyphs).expect("keys")),
        },
    );
    browser.redraw(cx);
}

fn send(browser: &Browser, cx: &mut TestAppContext, msg: PanelMsg) {
    let sent = (browser.handle).update(cx, |view, window, cx| view.panel_msg(msg, window, cx));
    sent.expect("the window is open");
    browser.redraw(cx);
}

fn open_actions(browser: &Browser, cx: &mut TestAppContext) {
    send(browser, cx, PanelMsg::RowActions(RowActionsMsg::Toggle));
}

fn actions_open(browser: &Browser, cx: &mut TestAppContext) -> bool {
    browser.view(cx, |view| view.panel.actions_open())
}

fn bar_with_results(cx: &mut TestAppContext) -> Browser {
    let browser = Browser::open(cx);
    browser.keys(cx, "cmd-l");
    browser.typed(cx, "example");
    browser.redraw(cx);
    assert!(browser.view(cx, |view| !view.panel.result.items.is_empty()));
    browser
}

fn chosen_action(browser: &Browser, cx: &mut TestAppContext) -> Option<RowAction> {
    browser.view(cx, |view| {
        let at = view.panel.row_actions.as_ref()?.selected;
        view.panel.row_action_list().get(at).copied()
    })
}

fn press_until(browser: &Browser, cx: &mut TestAppContext, wanted: RowAction) {
    open_actions(browser, cx);
    for _ in 0..4 {
        if chosen_action(browser, cx) == Some(wanted) {
            return;
        }
        browser.keys(cx, "down");
    }
    panic!("{wanted:?} is not offered");
}

#[gpui::test]
fn escape_returns_to_the_same_query_and_result(cx: &mut TestAppContext) {
    let browser = bar_with_results(cx);
    let selected = browser.view(cx, |view| view.panel.selected_index());
    open_actions(&browser, cx);
    browser.keys(cx, "down");
    assert_eq!(
        chosen_action(&browser, cx),
        Some(RowAction::OpenInBackground)
    );
    browser.keys(cx, "escape");
    assert!(!actions_open(&browser, cx));
    let (open, typed, row) = browser.view(cx, |view| {
        let panel = &view.panel;
        (
            panel.is_open(),
            panel.typed().to_owned(),
            panel.selected_index(),
        )
    });
    assert_eq!((open, typed.as_str(), row), (true, "example", selected));
    let field = browser.handle.update(cx, |view, window, cx| {
        view.panel.input.focus_handle(cx).is_focused(window)
    });
    assert!(field.expect("the window is open"));
}

#[gpui::test]
fn return_opens_the_result_in_a_background_tab(cx: &mut TestAppContext) {
    let browser = bar_with_results(cx);
    let (active, tabs) = (browser.active(), browser.tab_count());
    press_until(&browser, cx, RowAction::OpenInBackground);
    browser.keys(cx, "enter");
    assert_eq!(browser.active(), active);
    assert_eq!(browser.tab_count(), tabs + 1);
    assert!(!browser.view(cx, |view| view.panel.is_open()));
}

#[gpui::test]
fn a_settings_address_opens_settings_and_no_background_tab(cx: &mut TestAppContext) {
    use crate::mock::HostCall;

    let browser = bar_with_results(cx);
    browser.keys(cx, "cmd-a");
    browser.typed(cx, "ardia://settings");
    browser.redraw(cx);
    let tabs = browser.tab_count();
    let _ = browser.host.take_calls();
    press_until(&browser, cx, RowAction::OpenInBackground);
    browser.keys(cx, "enter");
    let settings = HostCall::Utility(crate::UtilityWindowKind::Settings);
    assert!(browser.host.take_calls().contains(&settings));
    assert_eq!(browser.tab_count(), tabs);
}

#[gpui::test]
fn a_background_tab_opens_in_the_folder_that_return_would_use(cx: &mut TestAppContext) {
    for (opened_by, in_folder) in [("cmd-t", true), ("cmd-l", false), ("newTabInGroup", true)] {
        let browser = Browser::open(cx);
        let (current, folder) =
            super::command_routes::folder_with_a_current_tab(&browser, cx, "commandBar");
        if opened_by == "newTabInGroup" {
            browser.patch(cx, SettingsPatch::new().set("newTabPosition", "bottom"));
            super::command_routes::run(&browser, cx, opened_by);
        } else {
            browser.keys(cx, opened_by);
        }
        browser.typed(cx, "https://picked.example/");
        press_until(&browser, cx, RowAction::OpenInBackground);
        browser.keys(cx, "enter");
        assert_eq!(browser.active(), current, "{opened_by}");
        let state = browser.state();
        let opened = (state.tabs.values())
            .find(|tab| tab.url.starts_with("https://picked.example"))
            .expect("a background tab");
        let group = state.group_of(opened.id.as_str()).map(|g| &g.id);
        assert_eq!(group, in_folder.then_some(&folder), "{opened_by}");
        let tabs = &state.windows[&browser.window].tab_ids;
        let at = tabs.iter().position(|tab| *tab == current).expect("listed");
        assert_eq!(
            tabs.get(at + 1) == Some(&opened.id),
            opened_by == "cmd-t",
            "{opened_by}"
        );
    }
}

#[gpui::test]
fn return_copies_the_url_and_closes_the_bar(cx: &mut TestAppContext) {
    let browser = bar_with_results(cx);
    let url = browser.view(cx, |view| {
        view.panel
            .chosen()
            .and_then(|row| row.url())
            .map(str::to_owned)
    });
    press_until(&browser, cx, RowAction::CopyUrl);
    browser.keys(cx, "enter");
    assert_eq!(cx.read_from_clipboard().and_then(|item| item.text()), url);
    assert!(url.is_some() && !browser.view(cx, |view| view.panel.is_open()));
}

#[gpui::test]
fn a_refused_copy_leaves_the_bar_open(cx: &mut TestAppContext) {
    let browser = bar_with_results(cx);
    press_until(&browser, cx, RowAction::CopyUrl);
    cx.simulate_clipboard_refusing_writes(true);
    browser.keys(cx, "enter");
    assert!(browser.view(cx, |view| view.panel.is_open()));
}

#[gpui::test]
fn a_late_copy_closes_only_the_bar_it_came_from(cx: &mut TestAppContext) {
    for (ok, press, closes) in [
        (true, &[][..], true),
        (false, &[], false),
        (true, &["s"], false),
        (true, &["tab"], false),
        (true, &["down"], false),
        (true, &["up"], false),
        (true, &["cmd-a", "backspace"], false),
        (true, &["escape", "cmd-l"], false),
    ] {
        let browser = bar_with_results(cx);
        press_until(&browser, cx, RowAction::CopyUrl);
        let answer = cx.defer_next_clipboard_write();
        browser.keys(cx, "enter");
        assert!(browser.view(cx, |view| view.panel.is_open()));
        for keys in press {
            browser.keys(cx, keys);
        }
        answer(ok);
        cx.run_until_parked();
        let open = browser.view(cx, |view| view.panel.is_open());
        assert_eq!(open, !closes, "{ok} {press:?}");
    }
}

#[gpui::test]
fn only_hovering_lets_a_late_copy_close_the_bar(cx: &mut TestAppContext) {
    for (msg, closes) in [
        (PanelMsg::RowsHovered(true), true),
        (PanelMsg::RowActions(RowActionsMsg::Hover(1)), true),
        (PanelMsg::RowActions(RowActionsMsg::Toggle), false),
        (PanelMsg::Key(PanelKey::Next), false),
        (PanelMsg::Key(PanelKey::Tab), false),
        (PanelMsg::Key(PanelKey::LeaveScope), false),
    ] {
        let browser = bar_with_results(cx);
        press_until(&browser, cx, RowAction::CopyUrl);
        let answer = cx.defer_next_clipboard_write();
        browser.keys(cx, "enter");
        send(&browser, cx, msg.clone());
        answer(true);
        cx.run_until_parked();
        let open = browser.view(cx, |view| view.panel.is_open());
        assert_eq!(open, !closes, "{msg:?}");
    }
}

#[gpui::test]
fn a_late_paste_reaches_the_bar_whichever_answer_comes_first(cx: &mut TestAppContext) {
    for paste_first in [false, true] {
        let browser = bar_with_results(cx);
        let (send_text, text) = futures::channel::oneshot::channel::<Option<String>>();
        let text = std::sync::Mutex::new(Some(text));
        cx.update(|cx| {
            cx.set_global(PasteboardLater(std::sync::Arc::new(move || {
                let text = text.lock().unwrap().take()?;
                Some(Box::pin(async move { text.await.ok().flatten() }))
            })))
        });
        press_until(&browser, cx, RowAction::CopyUrl);
        let answer = cx.defer_next_clipboard_write();
        browser.keys(cx, "enter");
        browser.keys(cx, "cmd-v");
        if paste_first {
            send_text.send(Some("late".into())).expect("still reading");
            cx.run_until_parked();
            answer(true);
        } else {
            answer(true);
            cx.run_until_parked();
            send_text.send(Some("late".into())).expect("still reading");
        }
        cx.run_until_parked();
        let (open, typed) = browser.view(cx, |view| {
            (view.panel.is_open(), view.panel.typed().to_owned())
        });
        assert!(open && typed.ends_with("late"), "{paste_first} {typed}");
    }
}

#[gpui::test]
fn typing_closes_the_actions_and_edits_the_query(cx: &mut TestAppContext) {
    let browser = bar_with_results(cx);
    open_actions(&browser, cx);
    browser.typed(cx, "s");
    assert!(!actions_open(&browser, cx));
    assert_eq!(
        browser.view(cx, |view| view.panel.typed().to_owned()),
        "examples"
    );
}

#[gpui::test]
fn the_footer_button_opens_the_actions(cx: &mut TestAppContext) {
    let _clock = SteppedClock::start();
    let browser = bar_with_results(cx);
    crate::sidebar::motion_clock::advance(std::time::Duration::from_secs(1));
    browser.redraw(cx);
    browser.click(cx, "command-actions");
    assert!(actions_open(&browser, cx));
    let menu = browser.bounds(cx, "command-row-actions").expect("the menu");
    let button = browser.bounds(cx, "command-actions").expect("the button");
    assert!(menu.top() >= button.bottom());
}

fn check_list_at(
    cx: &mut TestAppContext,
    settings: &[(&str, &str)],
    keys: Option<&str>,
    wanted: Variant,
) {
    let browser = Browser::open(cx);
    for (key, value) in settings {
        browser.patch(cx, SettingsPatch::new().set(key, *value));
    }
    browser.new_tab(cx, "https://news.example/story");
    settle(&browser, cx);
    if let Some(keys) = keys {
        browser.keys(cx, keys);
    } else {
        let outcome = browser
            .host
            .store()
            .dispatch(Action::NewTab {
                window: browser.window.clone(),
                tab: state::NewTab::default(),
            })
            .expect("a blank tab");
        cx.run_until_parked();
        let tab = outcome.tab.expect("a tab id");
        browser.act(cx, Action::ActivateTab { tab });
    }
    settle(&browser, cx);
    browser.typed(cx, "example.com");
    settle(&browser, cx);
    let shown = browser.view(cx, |view| view.panel.variant);
    assert_eq!(shown, wanted);
    let tabs = browser.tab_count();
    browser.click(cx, "command-actions");
    settle(&browser, cx);
    let list = browser
        .bounds(cx, "command-row-actions")
        .unwrap_or_else(|| panic!("{wanted:?}: the list is drawn"));
    assert!(list.left() >= gpui::px(0.) && list.top() >= gpui::px(0.));
    let button = browser.bounds(cx, "command-actions").expect("the button");
    assert!(list.top() >= button.bottom(), "{wanted:?}");
    browser.keys(cx, "down");
    browser.keys(cx, "enter");
    assert_eq!(browser.tab_count(), tabs + 1, "{wanted:?}");
}

#[gpui::test]
fn the_list_opens_in_the_centred_bar(cx: &mut TestAppContext) {
    check_list_at(
        cx,
        &[("commandBarPlacement", "centred")],
        Some("cmd-l"),
        Variant::Floating,
    );
}

#[gpui::test]
fn the_list_opens_in_the_centred_new_tab_bar(cx: &mut TestAppContext) {
    check_list_at(
        cx,
        &[("newTabOpens", "commandBar")],
        Some("cmd-t"),
        Variant::Floating,
    );
}

#[gpui::test]
fn the_list_opens_on_the_new_tab_page(cx: &mut TestAppContext) {
    check_list_at(cx, &[], None, Variant::Hero);
}

#[gpui::test]
fn the_list_shows_the_keys_that_work(cx: &mut TestAppContext) {
    let platform = Platform::current();
    let label = |glyphs| Shortcut::parse_glyphs(glyphs).map(|keys| keys.format(platform));
    let split = if platform.is_mac() {
        "⌥↩"
    } else {
        "⌥⇧↩"
    };
    let browser = bar_with_results(cx);
    let keys = |cx: &mut TestAppContext, action: RowAction| {
        browser.view(cx, |view| {
            assert!(view.panel.actions_open());
            view.panel.row_action_keys(action, &view.state)
        })
    };
    open_actions(&browser, cx);
    assert_eq!(keys(cx, RowAction::CopyUrl), None);
    browser.keys(cx, "escape");
    browser.typed(cx, ".org");
    open_actions(&browser, cx);
    assert_eq!(keys(cx, RowAction::Open), label("↩"));
    assert_eq!(keys(cx, RowAction::OpenInSplitView), label(split));
    assert_eq!(keys(cx, RowAction::OpenInBackground), None);
    assert_eq!(keys(cx, RowAction::CopyUrl), label("⇧⌘C"));
    browser.keys(cx, "cmd-shift-c");
    let copied = cx.read_from_clipboard().and_then(|item| item.text());
    assert_eq!(copied.as_deref(), Some("https://example.org"));
    rebind(&browser, cx, "openResultInBackground", Some("⇧↩"));
    assert_eq!(keys(cx, RowAction::OpenInBackground), label("⇧↩"));
    rebind(&browser, cx, "openResultInBackground", Some(split));
    assert_eq!(keys(cx, RowAction::OpenInBackground), label(split));
    assert_eq!(keys(cx, RowAction::OpenInSplitView), None);
}

#[gpui::test]
fn the_list_shows_no_copy_key_that_edits_the_text(cx: &mut TestAppContext) {
    for (glyphs, press, copies) in [("⌘←", "cmd-left", false), ("⌘J", "cmd-j", true)] {
        let browser = bar_with_results(cx);
        browser.typed(cx, ".org");
        browser.act(
            cx,
            Action::SetShortcut {
                id: "copyUrl".into(),
                shortcut: Shortcut::parse_glyphs(glyphs),
            },
        );
        open_actions(&browser, cx);
        let shown = browser.view(cx, |view| {
            assert!(view.panel.actions_open());
            view.panel.row_action_keys(RowAction::CopyUrl, &view.state)
        });
        assert_eq!(shown.is_some(), copies, "{glyphs}");
        cx.write_to_clipboard(gpui::ClipboardItem::new_string("before".into()));
        browser.keys(cx, press);
        let copied = cx.read_from_clipboard().and_then(|item| item.text());
        assert_eq!(copied.as_deref() != Some("before"), copies, "{glyphs}");
    }
}

#[gpui::test]
fn an_empty_bar_shows_no_copy_key_for_another_tab(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    browser.patch(cx, SettingsPatch::new().set("newTabOpens", "commandBar"));
    browser.new_tab(cx, "https://news.example/story");
    settle(&browser, cx);
    browser.keys(cx, "cmd-t");
    settle(&browser, cx);
    if browser.view(cx, |view| view.panel.chosen().is_none()) {
        browser.keys(cx, "down");
    }
    open_actions(&browser, cx);
    let (typed, first, copy) = browser.view(cx, |view| {
        let panel = &view.panel;
        (
            panel.typed().to_owned(),
            panel.row_action_list().first().copied(),
            panel.row_action_keys(RowAction::CopyUrl, &view.state),
        )
    });
    assert_eq!((typed.as_str(), first), ("", Some(RowAction::SwitchToTab)));
    assert_eq!(copy, None);
}

#[gpui::test]
fn the_actions_shortcut_is_a_remappable_command(cx: &mut TestAppContext) {
    let browser = bar_with_results(cx);
    browser.keys(cx, "cmd-k");
    assert!(!actions_open(&browser, cx), "no key by default");
    rebind(&browser, cx, "showActions", Some("⌘K"));
    browser.keys(cx, "cmd-k");
    assert!(actions_open(&browser, cx));
    browser.keys(cx, "escape");
    rebind(&browser, cx, "showActions", Some("⌥⌘J"));
    browser.keys(cx, "cmd-k");
    assert!(!actions_open(&browser, cx));
    browser.keys(cx, "cmd-alt-j");
    assert!(actions_open(&browser, cx));
    browser.keys(cx, "escape");

    rebind(&browser, cx, "showActions", None);
    browser.keys(cx, "cmd-alt-j");
    browser.keys(cx, "cmd-k");
    assert!(!actions_open(&browser, cx));
    assert_eq!(
        crate::keybindings::hint(&browser.state(), "showActions"),
        None
    );
}

#[gpui::test]
fn command_k_outside_the_bar_leaves_the_page_its_key(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    rebind(&browser, cx, "showActions", Some("⌘K"));
    let tabs = browser.tab_count();
    browser.keys(cx, "cmd-k");
    assert!(!browser.view(cx, |view| view.panel.is_open()));
    assert_eq!(browser.tab_count(), tabs);
}

#[gpui::test]
fn the_list_opens_under_the_sidebar_address_field(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    rebind(&browser, cx, "showActions", Some("⌘K"));
    browser.patch(cx, SettingsPatch::new().set("addressBar", "sidebar"));
    browser.new_tab(cx, "https://news.example/story");
    settle(&browser, cx);
    browser.keys(cx, "cmd-l");
    settle(&browser, cx);
    browser.typed(cx, "example.com");
    settle(&browser, cx);
    assert_eq!(
        browser.view(cx, |view| view.panel.variant),
        Variant::Dropdown
    );
    assert!(browser.bounds(cx, "command-actions").is_none());
    let tabs = browser.tab_count();
    browser.keys(cx, "cmd-k");
    settle(&browser, cx);
    let list = browser.bounds(cx, "command-row-actions").expect("the list");
    assert!(list.left() >= gpui::px(0.) && list.top() >= gpui::px(0.));
    browser.keys(cx, "down");
    browser.keys(cx, "enter");
    assert_eq!(browser.tab_count(), tabs + 1);
}

#[gpui::test]
fn own_shortcuts_run_on_the_highlighted_result(cx: &mut TestAppContext) {
    for background in ["⇧↩", "⌘J"] {
        let browser = bar_with_results(cx);
        rebind(&browser, cx, "showActions", Some("⌘K"));
        rebind(&browser, cx, "openResultInBackground", Some(background));
        let press = if background == "⌘J" {
            "cmd-j"
        } else {
            "shift-enter"
        };
        for open_list_first in [false, true] {
            let (active, tabs) = (browser.active(), browser.tab_count());
            if !browser.view(cx, |view| view.panel.is_open()) {
                browser.keys(cx, "cmd-l");
                browser.typed(cx, "example");
            }
            if open_list_first {
                browser.keys(cx, "cmd-k");
                assert!(actions_open(&browser, cx));
            }
            browser.keys(cx, press);
            assert_eq!(browser.tab_count(), tabs + 1, "{background}");
            assert_eq!(browser.active(), active, "{background}");
        }
    }
}
