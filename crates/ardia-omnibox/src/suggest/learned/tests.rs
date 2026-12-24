use super::super::{OpenTabRow, PageRow, build_suggestions};
use super::*;
use crate::engines::built_in_engines;
use crate::picks::LearnedPick;
use crate::{Millis, TabId};

const NOW: Millis = 1_795_656_501_578;
const T3_CODE: &str = "https://github.com/pingdotgg/t3code";
const T3_CHAT: &str = "https://t3.chat/";
const T3_STACK: &str = "https://t3.example/";

fn page(url: &'static str, title: &'static str, visits: u32) -> PageRow<'static> {
    PageRow {
        url,
        title,
        favicon: None,
        visits,
        last_visit: NOW - 1000,
    }
}

fn index() -> SuggestionIndex {
    SuggestionIndex::build(
        [
            page(T3_CODE, "pingdotgg/t3code", 3),
            page(T3_CHAT, "T3 Chat", 40),
            page(T3_STACK, "Stack", 2),
        ],
        [],
    )
}

fn typed(
    text: &str,
    learned: Option<LearnedPick<'_>>,
    tabs: &[OpenTabRow<'_>],
    change: impl FnOnce(&mut SuggestOptions<'_>),
) -> SuggestionResult {
    let engines = built_in_engines();
    let mut options = SuggestOptions::new(&engines[0], NOW);
    options.learned = learned;
    change(&mut options);
    build_suggestions(text, &index(), tabs, &options)
}

fn exact(url: &str) -> Option<LearnedPick<'_>> {
    Some(LearnedPick { url, exact: true })
}

fn urls(result: &SuggestionResult) -> Vec<&str> {
    result.items.iter().filter_map(Suggestion::url).collect()
}

#[test]
fn a_learned_page_leads_over_another_sites_completed_address() {
    let before = typed("t3", None, &[], |_| {});
    assert_eq!(before.completion, ".chat");
    let after = typed("t3", exact(T3_CODE), &[], |_| {});
    assert_eq!(after.completion, "");
    assert_eq!(urls(&after)[..2], [T3_CODE, T3_CHAT]);
    assert_eq!(
        urls(&after).iter().filter(|url| **url == T3_CODE).count(),
        1
    );
    assert_eq!(after.items.len(), before.items.len());
    let via = after.items.first().and_then(|row| after.via_of(row));
    assert_eq!(via, Some(SuggestionVia::LearnedPick));
}

#[test]
fn a_learned_page_whose_address_starts_with_the_text_completes_it() {
    let result = typed("T3", exact(T3_STACK), &[], |_| {});
    assert_eq!(result.completion, ".example");
    assert_eq!(urls(&result).first(), Some(&T3_STACK));
}

#[test]
fn a_learned_section_opens_that_section() {
    const INTRO: &str = "https://docs.example/guide#intro";
    const INSTALL: &str = "https://docs.example/guide#install";
    let index = SuggestionIndex::build([page(INTRO, "Intro", 9), page(INSTALL, "Install", 1)], []);
    let engines = built_in_engines();
    for (section, text) in [(INTRO, "guide"), (INSTALL, "guide"), (INSTALL, "docs")] {
        let mut options = SuggestOptions::new(&engines[0], NOW);
        options.learned = exact(section);
        let result = build_suggestions(text, &index, &[], &options);
        assert_eq!(urls(&result).first(), Some(&section), "{text}");
        if section == INSTALL {
            assert_eq!(result.completion, "");
        }
    }
}

#[test]
fn a_learned_page_that_is_open_switches_to_its_tab() {
    let id = TabId::from("t1".to_owned());
    let tabs = [OpenTabRow {
        id: &id,
        url: T3_CODE,
        title: "pingdotgg/t3code",
        custom_title: None,
        favicon: None,
    }];
    let first = |tabs_switch: bool| {
        let result = typed("t3", exact(T3_CODE), &tabs, |options| {
            options.switch_to_open_tab = tabs_switch;
        });
        match result.items.first() {
            Some(Suggestion::Page { url, tab_id, .. }) => (url.clone(), tab_id.clone()),
            other => panic!("{other:?}"),
        }
    };
    assert_eq!(first(true), (T3_CODE.to_owned(), Some(id.clone())));
    assert_eq!(first(false), (T3_CODE.to_owned(), None));
}

#[test]
fn part_of_a_learned_text_only_replaces_a_plain_search() {
    let part = |url| Some(LearnedPick { url, exact: false });
    let completed = typed("t3", part(T3_CODE), &[], |_| {});
    assert_eq!(completed, typed("t3", None, &[], |_| {}));
    let searched = typed("zz", part(T3_CODE), &[], |_| {});
    assert_eq!(urls(&searched).first(), Some(&T3_CODE));
}

#[test]
fn a_learned_page_never_leads_where_it_would_surprise() {
    let unchanged = |text: &str, url: &str, change: fn(&mut SuggestOptions<'_>)| {
        assert_eq!(
            typed(text, exact(url), &[], change),
            typed(text, None, &[], change),
            "{text}"
        );
    };
    unchanged("t3", "https://gone.example/", |_| {});
    unchanged("t3", T3_CODE, |o| o.prevent_inline = true);
    unchanged("t3", T3_CODE, |o| o.website_first = false);
    unchanged("t3", T3_CODE, |o| o.current_url = Some(T3_CODE));
    unchanged("t3", T3_CODE, |o| o.limit = 0);
    unchanged("t3 ", T3_CODE, |_| {});
    unchanged("t3.chat", T3_CODE, |_| {});
    unchanged("?t3", T3_CODE, |_| {});
    unchanged("", T3_CODE, |_| {});
}
