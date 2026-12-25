use std::collections::BTreeSet;

use ardia_state::history::{History, HistoryEntry, MAX_ENTRIES, MAX_VISIT_TIMES};
use ardia_state::sync_engine::IndexMap;

type Updates = IndexMap<String, Option<HistoryEntry>>;

fn merged_entry(now: &HistoryEntry, update: &HistoryEntry) -> HistoryEntry {
    let times: BTreeSet<i64> = now
        .visit_times
        .iter()
        .chain(update.visit_times.iter())
        .copied()
        .collect();
    let mut times: Vec<i64> = times.into_iter().collect();
    times = times.split_off(times.len().saturating_sub(MAX_VISIT_TIMES));
    HistoryEntry {
        url: now.url.clone(),
        title: if now.title.is_empty() {
            update.title.clone()
        } else {
            now.title.clone()
        },
        favicon: now.favicon.clone(),
        visits: now.visits.max(update.visits),
        last_visit: times.last().copied().unwrap_or(update.last_visit),
        visit_times: times,
    }
}

pub(super) fn merged_history(current: &History, updates: &Updates) -> Option<History> {
    if current.len() + updates.len() > MAX_ENTRIES {
        let next = rebuilt(current, updates);
        return (next != *current).then_some(next);
    }
    let mut next = current.clone();
    let mut changed = false;
    let mut others = Vec::new();
    for (url, update) in updates {
        let same = current.get(url).filter(|entry| entry.url == *url);
        match (same, update) {
            (Some(_), None) => {
                next.remove(url);
                changed = true;
            }
            (Some(now), Some(update)) => {
                let merged = merged_entry(now, update);
                if merged != *now {
                    next.upsert(merged);
                    changed = true;
                }
            }
            (None, Some(update)) => others.push(update),
            (None, None) => {}
        }
    }
    for update in others {
        let older_kept = next
            .get(&update.url)
            .is_some_and(|kept| kept.last_visit < update.last_visit);
        if !older_kept {
            next.upsert(update.clone());
            changed = true;
        }
    }
    changed.then_some(next)
}

fn rebuilt(current: &History, updates: &Updates) -> History {
    let mut by_url: IndexMap<String, HistoryEntry> = current
        .entries()
        .filter(|entry| !matches!(updates.get(&entry.url), Some(None)))
        .map(|entry| (entry.url.clone(), entry.clone()))
        .collect();
    for (url, update) in updates {
        let Some(update) = update else { continue };
        let entry = by_url
            .get(url)
            .map_or_else(|| update.clone(), |now| merged_entry(now, update));
        by_url.insert(url.clone(), entry);
    }
    let mut list: Vec<HistoryEntry> = by_url.into_values().collect();
    list.sort_by_key(|entry| std::cmp::Reverse(entry.last_visit));
    History::from_entries(list)
}

#[cfg(test)]
mod tests {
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
                visits: self.below(4) as u32,
                last_visit: times[times.len() - 1],
                visit_times: times,
            }
        }
    }

    #[test]
    fn merging_the_updates_matches_rebuilding_the_history() {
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
            let full = rebuilt(&current, &updates);
            let merged = merged_history(&current, &updates);
            assert_eq!(merged.is_some(), full != current, "seed {seed}");
            assert!(merged.is_none_or(|merged| merged == full), "seed {seed}");
        }
        assert!(clashes > 1_000, "{clashes}");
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
            let full = rebuilt(&current, &updates);
            let before = start.elapsed().as_secs_f64() * 1e3;
            let start = std::time::Instant::now();
            let merged = merged_history(&current, &updates).unwrap();
            let after = start.elapsed().as_secs_f64() * 1e3;
            assert_eq!(merged, full);
            println!("one remote visit into 50000 rows: {before:.2} ms, now {after:.3} ms");
        }
    }
}
