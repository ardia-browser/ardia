use super::*;

const T3: &str = "https://github.com/pingdotgg/t3code";
const TV: &str = "https://t3.example/";
const NOW: Millis = 1_795_656_501_578;
const DAY: Millis = 86_400_000;

fn leads(picks: &Picks, typed: &str, now: Millis) -> Option<(String, bool)> {
    picks
        .leading("", typed, now)
        .map(|pick| (pick.url.to_owned(), pick.exact))
}

fn picked(times: usize, typed: &str, url: &str) -> Picks {
    let mut picks = Picks::default();
    for at in 0..times {
        picks.record("", typed, Some(url), NOW + at as Millis);
    }
    picks
}

#[test]
fn a_page_leads_from_the_second_pick_for_the_same_text() {
    assert_eq!(leads(&picked(1, "t3", T3), "t3", NOW), None);
    let twice = picked(2, " T3 ", T3);
    assert_eq!(leads(&twice, "t3", NOW), Some((T3.to_owned(), true)));
    assert_eq!(leads(&twice, "t", NOW), None);
    assert_eq!(leads(&twice, "t3c", NOW), None);
}

#[test]
fn most_of_a_learned_text_finds_its_page_but_not_as_an_exact_pick() {
    let picks = picked(2, "t3 code", T3);
    assert_eq!(leads(&picks, "t3 c", NOW), Some((T3.to_owned(), false)));
    assert_eq!(leads(&picks, "t3", NOW), None);
}

#[test]
fn a_changed_habit_wins_within_four_picks_even_against_the_strongest_one() {
    let mut picks = picked(100, "t3", TV);
    assert_eq!(leads(&picks, "t3", NOW), Some((TV.to_owned(), true)));
    let mut switched = 0;
    while leads(&picks, "t3", NOW + 200) != Some((T3.to_owned(), true)) {
        picks.record("", "t3", Some(T3), NOW + 101 + switched);
        switched += 1;
    }
    assert!((2..=4).contains(&switched), "{switched}");
}

#[test]
fn choosing_something_else_twice_stops_a_page_from_leading() {
    let mut picks = picked(2, "t3", T3);
    picks.record("", "t3", None, NOW + 10);
    picks.record("", "t3", None, NOW + 11);
    assert_eq!(leads(&picks, "t3", NOW + 11), None);
}

#[test]
fn choosing_a_page_that_is_never_learned_still_stops_another_from_leading() {
    for other in ["file:///Users/me/t3.html", "ardia://settings"] {
        let mut picks = picked(2, "t3", T3);
        picks.record("", "t3", Some(other), NOW + 10);
        picks.record("", "t3", Some(other), NOW + 11);
        assert_eq!(leads(&picks, "t3", NOW + 11), None, "{other}");
        assert!(
            picks
                .of("")
                .iter()
                .all(|row| row.url.as_deref() != Some(other))
        );
    }
}

#[test]
fn a_search_never_outlives_the_page_it_corrected() {
    for typed in ["t3 code", "t3 co"] {
        let mut picks = picked(2, "t3 code", T3);
        assert!(picks.record("", typed, None, NOW + 10));
        assert!(picks.remove_urls("", &[T3.to_owned()]));
        assert!(picks.is_empty(), "{typed}");
        assert!(!picks.record("", typed, None, NOW + 11));
    }
    let mut searched = picked(2, "t3", T3);
    for at in 0..10 {
        searched.record("", "t3", None, NOW + 10 + at);
    }
    assert!(searched.is_empty());
    let orphan = json!({ "": [{ "text": "t3", "url": null, "hits": 3, "lastUsed": NOW }] });
    assert!(Picks::from_value(Some(&orphan)).is_empty());
}

#[test]
fn a_search_is_kept_only_where_a_page_was_learned() {
    let mut picks = picked(2, "t3", T3);
    assert!(!picks.record("", "private words", None, NOW));
    assert!(picks.of("").iter().all(|row| row.text == "t3"));
}

#[test]
fn addresses_and_forced_searches_are_never_learned() {
    let long = "a".repeat(MAX_TEXT_CHARS + 1);
    for typed in ["", "  ", "github.com", "https://t3.gg/x", "?t3", &long] {
        assert!(
            !picked(1, typed, T3).record("", typed, Some(T3), NOW),
            "{typed}"
        );
        assert!(picked(2, typed, T3).is_empty(), "{typed}");
    }
    for url in [
        "ardia://settings",
        "file:///etc/hosts",
        "javascript:alert(1)",
    ] {
        assert!(picked(2, "t3", url).is_empty(), "{url}");
    }
}

#[test]
fn unused_picks_fade_and_often_used_ones_fade_slower() {
    let twice = picked(2, "t3", T3);
    assert!(leads(&twice, "t3", NOW + 14 * DAY).is_some());
    assert!(leads(&twice, "t3", NOW + 60 * DAY).is_none());
    assert!(leads(&picked(20, "t3", T3), "t3", NOW + 60 * DAY).is_some());
}

#[test]
fn removing_clearing_and_forgetting_drop_what_was_typed() {
    let mut picks = picked(2, "t3", T3);
    picks.record("Profile 1", "t3", Some(T3), NOW);
    assert!(picks.remove_urls("", &[format!("{T3}/#readme")]));
    assert!(picks.of("").is_empty());
    assert_eq!(picks.of("Profile 1").len(), 1);
    assert!(!picks.clear_between("Profile 1", NOW + 1, NOW + 2));
    assert!(picks.clear_between("Profile 1", NOW, NOW));
    picks.record("Profile 1", "t3", Some(T3), NOW);
    assert!(picks.forget("Profile 1"));
    assert!(picks.is_empty());
}

#[test]
fn a_saved_list_reads_back_and_bad_rows_are_skipped() {
    let mut picks = picked(3, "t3", T3);
    picks.record("", "t3", None, NOW + 5);
    assert_eq!(Picks::from_value(Some(&picks.to_value())), picks);
    let bad = json!({ "": [
        1,
        { "text": "t3", "url": "javascript:alert(1)", "hits": 9, "lastUsed": 1 },
        { "text": "github.com", "url": T3, "hits": 9, "lastUsed": 1 },
        { "text": "t3", "url": T3, "hits": -1, "lastUsed": 1 },
        { "text": "t3", "url": T3, "hits": 1e300, "lastUsed": 1 },
    ], "x": 4 });
    let read = Picks::from_value(Some(&bad));
    assert_eq!(read.of("").len(), 1);
    assert_eq!(read.of("").first().map(|row| row.hits), Some(MAX_HITS));
    assert!(read.of("x").is_empty());
    assert!(Picks::from_value(None).is_empty());
}

#[test]
fn a_profile_keeps_its_newest_picks() {
    let mut picks = Picks::default();
    for at in 0..MAX_PER_PROFILE + 5 {
        picks.record("", &format!("word{at}"), Some(T3), NOW + at as Millis);
    }
    assert_eq!(picks.of("").len(), MAX_PER_PROFILE);
    assert_eq!(
        picks.of("").last().map(|row| row.text.as_str()),
        Some("word5")
    );
}

#[test]
fn every_short_run_of_picks_keeps_the_list_sound() {
    let choices = [
        ("t3", Some(T3)),
        ("t3", Some(TV)),
        ("t3", None),
        ("t3 c", Some(TV)),
    ];
    for run in 0..choices.len().pow(6) {
        let mut picks = Picks::default();
        let mut last = Vec::new();
        for step in 0..6 {
            let at = run / choices.len().pow(step) % choices.len();
            let (typed, url) = choices[at];
            picks.record("", typed, url, NOW + Millis::from(step));
            if typed == "t3" {
                last.push(url);
            }
            let rows = picks.of("");
            assert!(rows.len() <= choices.len());
            assert!(rows.is_empty() || rows.iter().any(|row| row.url.is_some()));
            assert!(
                rows.iter()
                    .all(|row| row.hits > 0.0 && row.hits <= MAX_HITS)
            );
        }
        if let Some([Some(a), Some(b), Some(c)]) = last.last_chunk::<3>()
            && a == b
            && b == c
        {
            let led = leads(&picks, "t3", NOW + 6).map(|(url, _)| url);
            assert_eq!(led.as_deref(), Some(*c), "{last:?}");
        }
    }
}
