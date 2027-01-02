use gpui::{Modifiers, MouseButton, TestAppContext, WindowHandle};
use serde_json::json;
use state::Action;
use state::history_index::{FullTextHit, HitKind, IndexStats, IndexStatus, SnippetPart};
use state::omnibox::suggest::Suggestion;
use state::settings::SettingsPatch;

use super::support::{
    Browser, active_profile as profile, click_selector as click, open_settings as settings,
    send_settings_command as send, shown,
};
use crate::host::UiHost;
use crate::mock::{HostCall, MockUiHost};
use crate::settings::SettingsWindowView;
use crate::settings::history_index::{OPEN, keep_label};
use crate::settings::panes::update_settings;

const POST: &str = "https://x.com/jane/status/123";

fn hit(url: &str, title: &str) -> FullTextHit {
    FullTextHit {
        kind: HitKind::Post,
        url: url.into(),
        title: title.into(),
        visited_ms: 1,
        snippet: vec![
            SnippetPart {
                text: "about ".into(),
                matched: false,
            },
            SnippetPart {
                text: "quantum".into(),
                matched: true,
            },
        ],
        source_url: Some("https://x.com/home".into()),
    }
}

fn turn_on(browser: &Browser, cx: &mut TestAppContext) {
    browser.act(
        cx,
        update_settings(SettingsPatch::new().set("historyFullTextEnabled", true)),
    );
}

fn search(browser: &Browser, cx: &mut TestAppContext, text: &str) {
    browser.open_history_by_keyboard(cx);
    browser.redraw(cx);
    browser.click(cx, "page-search");
    browser.typed(cx, text);
    browser.redraw(cx);
}

#[gpui::test]
fn page_text_results_open_the_exact_post(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    turn_on(&browser, cx);
    browser.host.page_text(|mock| {
        mock.hits = (0..9)
            .map(|n| hit(&format!("{POST}{n}"), &format!("Jane {n}")))
            .collect();
    });
    search(&browser, cx, "quantum");
    assert!(browser.bounds(cx, "history-text-hit-3").is_some());
    assert!(browser.bounds(cx, "history-text-hit-4").is_none());
    browser.click(cx, "history-text-more");
    assert!(browser.bounds(cx, "history-text-hit-8").is_some());
    browser.click(cx, "history-text-hit-0");
    let opened = format!("{POST}0");
    assert!(
        browser
            .host
            .calls()
            .iter()
            .any(|call| matches!(call, HostCall::Navigate { input, .. } if *input == opened))
    );
}

#[gpui::test]
fn page_text_results_are_reached_and_opened_from_the_keyboard(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    turn_on(&browser, cx);
    browser.host.page_text(|mock| {
        mock.hits = (0..3)
            .map(|n| hit(&format!("{POST}{n}"), &format!("Jane {n}")))
            .collect();
    });
    search(&browser, cx, "quantum");
    let on_row = |cx: &mut TestAppContext, row: &'static str| {
        browser.redraw(cx);
        let ring = browser.bounds(cx, "focus-ring");
        let row = browser.bounds(cx, row).unwrap();
        ring.is_some_and(|ring| row.contains(&ring.center()))
    };
    let reached = (0..12).any(|_| {
        browser.keys(cx, "tab");
        on_row(cx, "history-text-hit-0")
    });
    assert!(reached, "Tab reaches the first result");
    browser.keys(cx, "down down down up");
    assert!(on_row(cx, "history-text-hit-1"));
    browser.press_and_release(cx, "enter");
    let opened = format!("{POST}1");
    assert!(
        browser
            .host
            .calls()
            .iter()
            .any(|call| matches!(call, HostCall::Navigate { input, .. } if *input == opened))
    );
}

#[gpui::test]
fn delete_on_a_result_never_removes_rows_selected_before(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    turn_on(&browser, cx);
    let visited = |n: i64| state::history::HistoryEntry {
        url: format!("https://a.example/{n}"),
        title: format!("quantum {n}"),
        favicon: None,
        visits: 1,
        last_visit: state::store::now_ms() - n,
        visit_times: Vec::new(),
        earlier_visit: None,
    };
    browser.act(
        cx,
        Action::ReplaceHistory {
            profile: profile(&browser),
            entries: (0..3).map(visited).collect(),
        },
    );
    browser
        .host
        .page_text(|mock| mock.hits = vec![hit(POST, "Jane")]);
    browser.host.set_confirm_answer(true);
    search(&browser, cx, "quantum");
    let on_hit = |cx: &mut TestAppContext| {
        browser.redraw(cx);
        let row = browser.bounds(cx, "history-text-hit-0").unwrap();
        let ring = browser.bounds(cx, "focus-ring");
        ring.is_some_and(|ring| row.contains(&ring.center()))
    };
    let kept = |browser: &Browser| {
        let state = browser.host.store().snapshot();
        state
            .history_of(&profile(browser))
            .unwrap()
            .entries()
            .count()
    };
    assert!((0..12).any(|_| {
        browser.keys(cx, "tab");
        on_hit(cx)
    }));
    browser.keys(cx, "down space up");
    assert!(on_hit(cx));
    browser.keys(cx, "delete");
    browser.keys(cx, "backspace");
    assert_eq!(kept(&browser), 3);
    browser.keys(cx, "down delete");
    assert_eq!(
        kept(&browser),
        2,
        "the selected row goes from the list itself"
    );
}

#[gpui::test]
fn focus_stays_on_its_result_when_another_arrives_above_it(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    turn_on(&browser, cx);
    let jane = format!("{POST}1");
    browser
        .host
        .page_text(|mock| mock.hits = vec![hit(&jane, "Jane")]);
    search(&browser, cx, "quantum");
    let focused = (0..12).any(|_| {
        browser.keys(cx, "tab");
        browser.redraw(cx);
        let row = browser.bounds(cx, "history-text-hit-0").unwrap();
        let ring = browser.bounds(cx, "focus-ring");
        ring.is_some_and(|ring| row.contains(&ring.center()))
    });
    assert!(focused);
    browser.host.change_page_text(|mock| {
        mock.hits = vec![hit(&format!("{POST}2"), "New"), hit(&jane, "Jane")]
    });
    cx.run_until_parked();
    browser.redraw(cx);
    let row = browser.bounds(cx, "history-text-hit-1").unwrap();
    assert!(row.contains(&browser.bounds(cx, "focus-ring").unwrap().center()));
}

#[gpui::test]
fn coming_back_to_history_finds_text_stored_meanwhile(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    turn_on(&browser, cx);
    search(&browser, cx, "quantum");
    assert!(browser.bounds(cx, "history-text-hit-0").is_none());
    browser
        .host
        .store_page_text(|mock| mock.hits = vec![hit(POST, "Jane")]);
    browser.redraw(cx);
    browser.redraw(cx);
    assert!(browser.bounds(cx, "history-text-hit-0").is_some());
}

#[gpui::test]
fn results_whose_text_was_deleted_elsewhere_leave_an_open_history_page(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    turn_on(&browser, cx);
    browser
        .host
        .page_text(|mock| mock.hits = vec![hit(POST, "Jane")]);
    search(&browser, cx, "quantum");
    assert!(browser.bounds(cx, "history-text-hit-0").is_some());
    browser.host.change_page_text(|mock| mock.hits.clear());
    cx.run_until_parked();
    browser.redraw(cx);
    assert!(browser.bounds(cx, "history-text-hit-0").is_none());
}

#[gpui::test]
fn results_whose_text_was_deleted_elsewhere_leave_an_open_address_bar(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    turn_on(&browser, cx);
    browser
        .host
        .page_text(|mock| mock.hits = vec![hit(POST, "Jane")]);
    browser.keys(cx, "cmd-l");
    browser.typed(cx, "quantum");
    let listed = |cx: &mut TestAppContext| {
        browser.view(cx, |view| {
            let items = view.panel.result.items.iter();
            items
                .filter(|item| matches!(item, Suggestion::Provider { url, .. } if url == POST))
                .count()
        })
    };
    assert_eq!(listed(cx), 1);
    browser.host.change_page_text(|mock| mock.hits.clear());
    cx.run_until_parked();
    assert_eq!(listed(cx), 0);
    browser
        .host
        .change_page_text(|mock| mock.hits = vec![hit(POST, "Jane")]);
    cx.run_until_parked();
    assert_eq!(listed(cx), 1);
}

#[gpui::test]
fn page_text_is_never_asked_for_while_it_is_off(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    browser
        .host
        .page_text(|mock| mock.hits = vec![hit(POST, "Jane")]);
    search(&browser, cx, "quantum");
    assert!(browser.bounds(cx, "history-text-hits").is_none());
    assert_eq!(browser.host.page_text(|mock| mock.asked.clone()), [""; 0]);
}

#[gpui::test]
fn the_row_menu_searches_inside_one_page_and_the_filter_can_be_cleared(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    turn_on(&browser, cx);
    browser.act(
        cx,
        Action::RecordVisit {
            profile: profile(&browser),
            url: "https://docs.example/guide".into(),
            title: "Guide".into(),
            favicon: None,
        },
    );
    browser.open_history_by_keyboard(cx);
    browser.redraw(cx);
    let row = browser.drawn(cx, "history-link-0");
    let mut visual = browser.visual(cx);
    visual.simulate_mouse_down(row.center(), MouseButton::Right, Modifiers::none());
    visual.simulate_mouse_up(row.center(), MouseButton::Right, Modifiers::none());
    visual.run_until_parked();
    browser.click(cx, "history-menu-SearchPageText");
    browser.redraw(cx);
    assert!(browser.bounds(cx, "history-scope").is_some());
    let asked = browser.host.page_text(|mock| mock.asked.clone());
    assert_eq!(
        asked.last().map(String::as_str),
        Some("url:https://docs.example/guide")
    );
    browser.typed(cx, "install");
    browser.redraw(cx);
    let asked = browser.host.page_text(|mock| mock.asked.clone());
    assert_eq!(
        asked.last().map(String::as_str),
        Some("url:https://docs.example/guide install")
    );
    browser.click(cx, "history-clear-scope");
    browser.redraw(cx);
    assert!(browser.bounds(cx, "history-scope").is_none());
}

fn rules(host: &MockUiHost, key: &str) -> serde_json::Value {
    host.store().snapshot().settings.get(key).unwrap()
}

fn type_rule(cx: &mut TestAppContext, handle: WindowHandle<SettingsWindowView>, rule: &str) {
    click(cx, handle.into(), "history-index-rule-field");
    cx.simulate_input(handle.into(), rule);
    cx.run_until_parked();
    click(cx, handle.into(), "history-index-add-rule");
}

#[gpui::test]
fn rules_are_added_checked_and_removed_on_the_manage_page(cx: &mut TestAppContext) {
    let (host, handle) = settings(cx);
    host.page_text(|mock| {
        mock.stats = IndexStats {
            pages: 1_204,
            bytes: 38 << 20,
        };
    });
    send(cx, handle, OPEN);
    type_rule(cx, handle, "bank.example");
    assert_eq!(
        rules(&host, "historyFullTextBlockRules"),
        json!(["bank.example"])
    );
    send(cx, handle, "settings:sub:historyIndex:list:allow");
    send(cx, handle, "settings:sub:historyIndex:kind:regex");
    type_rule(cx, handle, "(");
    assert_eq!(rules(&host, "historyFullTextAllowRules"), json!([]));
    let problem = handle
        .read_with(cx, |view, _| {
            view.sub.history_index.problem().map(str::to_owned)
        })
        .unwrap();
    assert!(problem.is_some_and(|text| text.contains("unclosed group")));
    cx.simulate_input(handle.into(), "a)");
    cx.run_until_parked();
    click(cx, handle.into(), "history-index-add-rule");
    assert_eq!(
        rules(&host, "historyFullTextAllowRules"),
        json!(["regex:(a)"])
    );
    send(
        cx,
        handle,
        "settings:sub:historyIndex:remove:block:bank.example",
    );
    assert_eq!(rules(&host, "historyFullTextBlockRules"), json!([]));
}

#[gpui::test]
fn retention_takes_presets_forever_and_a_checked_number(cx: &mut TestAppContext) {
    let (host, handle) = settings(cx);
    send(cx, handle, OPEN);
    let days = |host: &MockUiHost| rules(host, "historyFullTextRetentionDays");
    send(cx, handle, "settings:sub:historyIndex:keep:0");
    assert_eq!(days(&host), json!(0));
    send(cx, handle, "settings:sub:historyIndex:keep:custom");
    cx.simulate_input(handle.into(), "9999");
    send(cx, handle, "settings:sub:historyIndex:saveDays");
    assert_eq!(days(&host), json!(0));
    assert!(shown(cx, handle.into(), "history-index-days-field"));
    cx.simulate_keystrokes(handle.into(), "backspace backspace");
    send(cx, handle, "settings:sub:historyIndex:saveDays");
    assert_eq!(days(&host), json!(99));
    assert!(!shown(cx, handle.into(), "history-index-days-field"));
    for (days, label) in [
        (0, "Forever"),
        (1, "1 day"),
        (45, "45 days"),
        (365, "1 year"),
    ] {
        assert_eq!(keep_label(days), label);
    }
}

#[gpui::test]
fn deleting_page_text_asks_first(cx: &mut TestAppContext) {
    let (host, handle) = settings(cx);
    host.page_text(|mock| mock.stats.pages = 3);
    send(cx, handle, OPEN);
    host.set_confirm_answer(false);
    send(cx, handle, "settings:sub:historyIndex:delete:all");
    assert_eq!(host.page_text(|mock| mock.deleted.len()), 0);
    host.set_confirm_answer(true);
    send(cx, handle, "settings:sub:historyIndex:delete:all");
    let day = 24 * 60 * 60 * 1000;
    let before = state::store::now_ms() - day;
    send(cx, handle, "settings:sub:historyIndex:delete:day");
    let deleted = host.page_text(|mock| mock.deleted.clone());
    assert_eq!(deleted[0], None);
    let after = state::store::now_ms() - day;
    assert!(deleted[1].is_some_and(|since| (before..=after).contains(&since)));
}

#[gpui::test]
fn a_failed_deletion_says_so_and_can_be_tried_again(cx: &mut TestAppContext) {
    let (host, handle) = settings(cx);
    host.page_text(|mock| {
        mock.stats.pages = 3;
        mock.delete_fails = true;
    });
    host.set_confirm_answer(true);
    send(cx, handle, OPEN);
    send(cx, handle, "settings:sub:historyIndex:delete:day");
    assert!(shown(cx, handle.into(), "history-index-retry"));
    assert_eq!(host.page_text(|mock| mock.stats.pages), 3);
    send(cx, handle, "settings:sub:historyIndex:retry");
    host.page_text(|mock| mock.delete_fails = false);
    send(cx, handle, "settings:sub:historyIndex:retry");
    assert!(!shown(cx, handle.into(), "history-index-retry"));
    let asked = host.page_text(|mock| mock.deleted.clone());
    assert_eq!(asked.len(), 3);
    assert!(asked[0].is_some() && asked.iter().all(|since| *since == asked[0]));
}

#[gpui::test]
fn the_manage_page_fields_follow_the_theme(cx: &mut TestAppContext) {
    let (host, handle) = settings(cx);
    send(cx, handle, OPEN);
    let mut styles = |appearance: &str| {
        host.dispatch(update_settings(
            SettingsPatch::new().set("appearance", appearance),
        ));
        cx.run_until_parked();
        handle
            .update(cx, |view, _, cx| {
                let inputs = view.sub.history_index.inputs();
                let styles: Vec<_> = inputs.map(|input| *input.read(cx).style()).collect();
                let wanted = crate::primitives::text_input::text_field_style(&view.look);
                assert_eq!(styles.len(), 2);
                assert!(styles.iter().all(|style| *style == wanted), "{appearance}");
                wanted
            })
            .unwrap()
    };
    assert!(styles("light") != styles("dark"));
}

#[gpui::test]
fn the_manage_page_follows_what_is_stored(cx: &mut TestAppContext) {
    let (host, handle) = settings(cx);
    host.page_text(|mock| mock.stats.pages = 3);
    send(cx, handle, OPEN);
    let count = |cx: &mut TestAppContext| {
        handle
            .update(cx, |view, _, _| view.sub.history_index.stored_pages())
            .unwrap()
    };
    assert_eq!(count(cx), Some(3));
    host.change_page_text(|mock| mock.stats.pages = 1);
    cx.run_until_parked();
    assert_eq!(count(cx), Some(1));
    host.store_page_text(|mock| mock.stats.pages = 2);
    cx.run_until_parked();
    assert_eq!(count(cx), Some(2));
    send(cx, handle, "settings:sub:open:sites");
    host.store_page_text(|mock| mock.stats.pages = 9);
    cx.run_until_parked();
    assert_eq!(count(cx), Some(2), "a page that isn't shown reads nothing");
}

#[gpui::test]
fn a_locked_key_offers_another_try(cx: &mut TestAppContext) {
    let (host, handle) = settings(cx);
    host.page_text(|mock| mock.problem = Some(IndexStatus::KeyUnavailable));
    send(cx, handle, OPEN);
    assert!(shown(cx, handle.into(), "history-index-retry"));
    host.page_text(|mock| mock.problem = None);
    send(cx, handle, "settings:sub:historyIndex:retry");
    assert!(!shown(cx, handle.into(), "history-index-retry"));
    assert_eq!(host.page_text(|mock| mock.retries), 1);
}
