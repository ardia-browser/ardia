use std::cmp::Reverse;
use std::collections::BTreeSet;

use state::history::{History, HistoryEntry, MAX_ENTRIES, earliest, page_key};
use state::sync_engine::IndexMap;

use super::Page;

type Updates = IndexMap<String, Option<HistoryEntry>>;

fn merged_entry(now: &HistoryEntry, update: &HistoryEntry) -> HistoryEntry {
    let times: BTreeSet<i64> = now
        .visit_times
        .iter()
        .chain(update.visit_times.iter())
        .copied()
        .collect();
    let mut entry = HistoryEntry {
        url: now.url.clone(),
        title: if now.title.is_empty() {
            update.title.clone()
        } else {
            now.title.clone()
        },
        favicon: now.favicon.clone().or_else(|| update.favicon.clone()),
        visits: now.visits.max(update.visits),
        last_visit: now.last_visit.max(update.last_visit),
        visit_times: times.into_iter().collect(),
        earlier_visit: earliest([now.earlier_visit, update.earlier_visit]),
    };
    entry.keep_newest_visits();
    let listed = u32::try_from(entry.visit_times.len()).unwrap_or(u32::MAX);
    entry.visits = entry.visits.max(listed);
    entry
}

fn merged_page(listed: Option<&HistoryEntry>, mut updates: Vec<&HistoryEntry>) -> HistoryEntry {
    updates.sort_by_key(|entry| (entry.last_visit, &entry.url));
    let address = updates[0].url.clone();
    let mut entries: Vec<HistoryEntry> = updates.into_iter().cloned().collect();
    if let Some(listed) = listed {
        match entries.iter_mut().find(|entry| entry.url == listed.url) {
            Some(update) => *update = merged_entry(listed, update),
            None => entries.push(listed.clone()),
        }
    }
    entries.sort_by_key(|entry| Reverse(entry.last_visit));
    let mut merged = entries.remove(0);
    for older in &entries {
        merged = merged_entry(&merged, older);
    }
    merged.url = address;
    merged
}

fn updated_pages<'a>(current: &History, updates: &'a Updates) -> IndexMap<Page<'a>, HistoryEntry> {
    let mut pages: IndexMap<Page, Vec<&HistoryEntry>> = IndexMap::default();
    for update in updates.values().flatten() {
        pages.entry(page_key(&update.url)).or_default().push(update);
    }
    pages
        .into_iter()
        .map(|(page, updates)| (page, merged_page(current.get(&updates[0].url), updates)))
        .collect()
}

pub(super) fn merged_history(current: &History, updates: &Updates) -> Option<History> {
    let pages = updated_pages(current, updates);
    if current.len() + pages.len() > MAX_ENTRIES {
        let removed = |entry: &HistoryEntry| matches!(updates.get(&entry.url), Some(None));
        let kept = current
            .entries()
            .filter(|entry| !removed(entry) && !pages.contains_key(&page_key(&entry.url)));
        let next = History::from_entries(kept.chain(pages.values()).cloned());
        return (next != *current).then_some(next);
    }
    let mut next = current.clone();
    let mut changed = false;
    for (url, update) in updates {
        if update.is_none()
            && !pages.contains_key(&page_key(url))
            && current.get(url).is_some_and(|entry| entry.url == *url)
        {
            changed |= next.remove(url);
        }
    }
    for entry in pages.into_values() {
        if current.get(&entry.url) != Some(&entry) {
            next.upsert(entry);
            changed = true;
        }
    }
    changed.then_some(next)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    struct Steps(u64);

    impl Steps {
        fn below(&mut self, limit: u64) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0 % limit
        }

        fn entry(&mut self) -> HistoryEntry {
            let end = ["", "/", "#top", "/#top", "#/route", "/#/route", "?q=1"];
            let page = self.below(6);
            let end = end[self.below(end.len() as u64) as usize];
            let mut times: Vec<i64> = (0..=self.below(3)).map(|_| self.below(9) as i64).collect();
            times.sort_unstable();
            times.dedup();
            HistoryEntry {
                url: format!("https://p{page}.example{end}"),
                title: ["", "One", "Two"][self.below(3) as usize].to_owned(),
                favicon: None,
                visits: (times.len() as u64 + self.below(4)) as u32,
                last_visit: times[times.len() - 1],
                visit_times: times,
                earlier_visit: (self.below(2) == 0).then(|| -(self.below(5) as i64)),
            }
        }
    }

    #[test]
    fn a_synced_copy_of_the_remembered_visit_is_cleared_once() {
        let url = "https://often.example/";
        let first = 1_750_000_000_000;
        let mut cleared = History::default();
        for visit in 0..=100 {
            cleared.record_visit(url, "", None, first + 10 * visit);
        }
        cleared.remove_between(first + 590, first + 1_001);
        let entry = cleared.get(url).unwrap();
        assert_eq!((entry.visits, entry.earlier_visit), (59, Some(first)));
        for (synced, admitted) in [(-2, true), (-1, false), (0, false), (1, false), (2, true)] {
            let key = format!("h:{url}");
            let value = serde_json::json!({ "t": "", "n": 1, "vt": [first + synced] });
            let visible = [(key.clone(), value)].into_iter().collect();
            let changed = [key].into_iter().collect();
            let plan = super::super::plan_apply(&cleared, &visible, &changed, first + 9_999);
            let plan = plan.expect("a valid record");
            assert_eq!(!plan.add.is_empty(), admitted, "{synced} ms apart");
            let mut history =
                merged_history(&cleared, &plan.updates).unwrap_or_else(|| cleared.clone());
            let listed = &history.get(url).unwrap().visit_times;
            assert_eq!(listed.contains(&(first + synced)), admitted);
            history.remove_between(first - 1, first + 2);
            let left = history.get(url).unwrap().visits;
            if !admitted {
                assert_eq!(left, 58, "{synced} ms apart");
            }
        }
    }

    #[test]
    fn a_merged_page_remembers_the_oldest_visit_it_drops() {
        let page = |times: std::ops::RangeInclusive<i64>, earlier_visit| HistoryEntry {
            url: "https://a.example/".into(),
            title: String::new(),
            favicon: None,
            visits: 40,
            last_visit: *times.end(),
            visit_times: times.collect(),
            earlier_visit,
        };
        for (now, update, earlier) in [
            (page(1..=40, None), page(41..=80, None), Some(1)),
            (page(41..=80, None), page(1..=40, Some(-5)), Some(-5)),
            (page(1..=20, Some(-5)), page(21..=40, Some(-9)), Some(-9)),
            (page(1..=20, None), page(21..=40, None), None),
        ] {
            let merged = merged_entry(&now, &update);
            assert_eq!(merged.earlier_visit, earlier);
            assert_eq!(merged.last_visit, now.last_visit.max(update.last_visit));
            assert_eq!(merged.visit_times.iter().max(), Some(&merged.last_visit));
        }
    }

    fn check_against_every_visit(current: &History, updates: &Updates, case: &str) {
        #[derive(Default)]
        struct Known<'a> {
            times: BTreeSet<i64>,
            listed: Option<&'a str>,
            planned: BTreeSet<(i64, &'a str)>,
            titles: BTreeMap<&'a str, (i64, &'a str)>,
            visits: u32,
        }
        let mut known: BTreeMap<Page, Known> = BTreeMap::new();
        let rows = current.entries().map(|entry| (entry, false));
        let planned = updates.values().flatten().map(|entry| (entry, true));
        for (entry, planned) in rows.chain(planned) {
            let page = known.entry(page_key(&entry.url)).or_default();
            page.times.extend(&entry.visit_times);
            if planned {
                page.planned.insert((entry.last_visit, &entry.url));
            } else {
                page.listed = Some(&entry.url);
            }
            let title = page.titles.entry(&entry.url).or_default();
            title.0 = title.0.max(entry.last_visit);
            if title.1.is_empty() {
                title.1 = &entry.title;
            }
            page.visits = page.visits.max(entry.visits);
        }
        known.retain(|_, page| {
            let removed = page
                .listed
                .is_some_and(|url| updates.get(url) == Some(&None));
            !page.planned.is_empty() || !removed
        });
        let changed = merged_history(current, updates);
        assert!(
            changed.as_ref().is_none_or(|next| next != current),
            "{case}"
        );
        let merged = changed.unwrap_or_else(|| current.clone());
        assert_eq!(merged.len(), known.len(), "{case}");
        for mut page in known.into_values() {
            let first = page.planned.first().map(|(_, url)| *url);
            let url = first.or(page.listed).unwrap();
            let entry = merged.get(url).unwrap();
            assert_eq!(entry.url, url, "{case}");
            assert!(page.times.iter().eq(&entry.visit_times), "{case}");
            assert_eq!(page.times.last(), Some(&entry.last_visit), "{case}");
            assert_eq!(
                entry.visits,
                page.visits.max(page.times.len() as u32),
                "{case}"
            );
            page.titles.retain(|_, (_, title)| !title.is_empty());
            let newest = page.titles.values().map(|(at, _)| *at).max();
            let titles: Vec<&str> = page
                .titles
                .values()
                .filter(|(at, _)| Some(*at) == newest)
                .map(|(_, title)| *title)
                .collect();
            let titled = titles.is_empty() && entry.title.is_empty();
            assert!(
                titled || titles.contains(&&*entry.title),
                "{case}: {titles:?}"
            );
        }
        let again = merged_history(&merged, updates).unwrap_or_else(|| merged.clone());
        assert!(merged.entries().all(|entry| {
            let same = again.get(&entry.url).unwrap();
            same.url == entry.url && same.visit_times == entry.visit_times
        }));
    }

    #[test]
    fn no_mix_of_addresses_loses_a_visit() {
        let mut clashes = 0;
        for seed in 1..=20_000u64 {
            let mut steps = Steps(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
            let rows: Vec<HistoryEntry> = (0..steps.below(9)).map(|_| steps.entry()).collect();
            let current = History::from_entries(rows);
            let mut updates = Updates::new();
            for _ in 0..steps.below(7) {
                let entry = steps.entry();
                let removes = steps.below(4) == 0;
                updates.insert(entry.url.clone(), (!removes).then_some(entry));
            }
            clashes += updates
                .keys()
                .filter(|url| current.get(url).is_some_and(|kept| kept.url != **url))
                .count();
            check_against_every_visit(&current, &updates, &format!("seed {seed}"));
        }
        assert!(clashes > 1_000, "{clashes}");
    }

    #[test]
    fn the_newer_address_keeps_its_visits_and_title_from_either_side() {
        let page = |url: &str, title: &str, times: &[i64]| HistoryEntry {
            url: url.into(),
            title: title.into(),
            favicon: None,
            visits: times.len() as u32,
            last_visit: times[times.len() - 1],
            visit_times: times.to_vec(),
            earlier_visit: None,
        };
        let older = page("https://a.example/docs", "Old", &[10, 20]);
        let newer = page("https://a.example/docs/", "New", &[30, 40, 50]);
        for (here, synced) in [(&older, &newer), (&newer, &older)] {
            let current = History::from_entries([here.clone()]);
            let updates = Updates::from([(synced.url.clone(), Some(synced.clone()))]);
            let merged = merged_history(&current, &updates).unwrap();
            assert_eq!(merged.len(), 1);
            let entry = merged.get(&here.url).unwrap();
            assert_eq!(entry.url, synced.url);
            assert_eq!(entry.visit_times, [10, 20, 30, 40, 50]);
            assert_eq!((entry.last_visit, entry.visits), (50, 5));
            assert_eq!(entry.title, "New");
        }
    }

    #[test]
    fn one_remote_visit_shares_the_rows_it_did_not_touch() {
        let row = |i: i64| HistoryEntry {
            url: format!("https://site{i}.example/"),
            title: "Page".to_owned(),
            favicon: None,
            visits: 1,
            last_visit: i,
            visit_times: vec![i],
            earlier_visit: None,
        };
        let current = History::from_entries((0..5_000).map(row));
        let updates = Updates::from([(row(9_000).url, Some(row(9_000)))]);
        let next = merged_history(&current, &updates).unwrap();
        assert_eq!(next.len(), current.len() + 1);
        let delta = next.changed_since(&current).expect("an incremental change");
        drop(delta);
        assert!(std::ptr::eq(
            current.get("https://site7.example/").unwrap(),
            next.get("https://site7.example/").unwrap()
        ));
        if std::env::var_os("ARDIA_BULK_BENCH").is_some() {
            let current = History::from_entries((10_000..60_000).map(row));
            let start = std::time::Instant::now();
            let merged = merged_history(&current, &updates).unwrap();
            let took = start.elapsed().as_secs_f64() * 1e3;
            assert_eq!(merged.len(), current.len() + 1);
            println!("one remote visit into 50000 rows: {took:.3} ms");
        }
    }

    #[test]
    fn every_mix_of_three_addresses_and_the_size_limit_keeps_every_visit() {
        const URLS: [&str; 3] = [
            "https://a.example",
            "https://a.example/",
            "https://b.example/",
        ];
        let mk = |url: &str, t: i64, title: &str| HistoryEntry {
            url: url.to_owned(),
            title: title.to_owned(),
            favicon: None,
            visits: 1,
            last_visit: t,
            visit_times: vec![t],
            earlier_visit: None,
        };

        let mut cases = 0usize;
        let mut alias_clashes = 0usize;
        for c0 in 0..3u8 {
            for c1 in 0..3u8 {
                for c2 in 0..3u8 {
                    let mut rows = Vec::new();
                    for (idx, state) in [c0, c1, c2].into_iter().enumerate() {
                        match state {
                            1 => rows.push(mk(URLS[idx], 10, "")),
                            2 => rows.push(mk(URLS[idx], 20, "Cur")),
                            _ => {}
                        }
                    }
                    let current = History::from_entries(rows);
                    for u0 in 0..5u8 {
                        for u1 in 0..5u8 {
                            for u2 in 0..5u8 {
                                let mut updates = Updates::new();
                                for (idx, op) in [u0, u1, u2].into_iter().enumerate() {
                                    match op {
                                        1 => {
                                            updates.insert(URLS[idx].to_owned(), None);
                                        }
                                        2 => {
                                            updates.insert(
                                                URLS[idx].to_owned(),
                                                Some(mk(URLS[idx], 5, "Old")),
                                            );
                                        }
                                        3 => {
                                            updates.insert(
                                                URLS[idx].to_owned(),
                                                Some(mk(URLS[idx], 15, "Mid")),
                                            );
                                        }
                                        4 => {
                                            updates.insert(
                                                URLS[idx].to_owned(),
                                                Some(mk(URLS[idx], 25, "New")),
                                            );
                                        }
                                        _ => {}
                                    }
                                }
                                alias_clashes += updates
                                    .keys()
                                    .filter(|url| {
                                        current.get(url).is_some_and(|kept| kept.url != **url)
                                    })
                                    .count();
                                let case =
                                    format!("current=({c0},{c1},{c2}) updates=({u0},{u1},{u2})");
                                check_against_every_visit(&current, &updates, &case);
                                cases += 1;
                            }
                        }
                    }
                }
            }
        }
        assert_eq!(cases, 27 * 125);
        assert!(alias_clashes > 0);

        let full_current = History::from_entries((0..MAX_ENTRIES).map(|i| {
            let t = (i as i64) + 1;
            mk(&format!("https://cap-{i}.example/"), t, "Cap")
        }));
        let boundary_updates = Updates::from([
            ("https://cap-0.example/".to_owned(), None),
            (
                "https://brand-new-cap.example/".to_owned(),
                Some(mk(
                    "https://brand-new-cap.example/",
                    (MAX_ENTRIES as i64) + 100,
                    "New",
                )),
            ),
        ]);
        let merged = merged_history(&full_current, &boundary_updates).unwrap();
        assert_eq!(merged.len(), MAX_ENTRIES);
        assert!(merged.get("https://cap-0.example/").is_none());
        assert!(merged.get("https://brand-new-cap.example/").is_some());

        let alias = "https://cap-0.example/#part";
        let older_alias = Updates::from([(alias.to_owned(), Some(mk(alias, 0, "Old")))]);
        let merged = merged_history(&full_current, &older_alias).unwrap();
        assert_eq!(merged.len(), MAX_ENTRIES);
        let entry = merged.get(alias).unwrap();
        assert_eq!((entry.last_visit, entry.title.as_str()), (1, "Cap"));
        assert_eq!(entry.visit_times, [0, 1]);
    }
}
