use crate::json;
use crate::model::Millis;
use crate::omnibox::suggest::PageRow;
use rows::Rows;
pub(crate) use rows::key as page_key;
pub use rows::{SharedEntry, same_entry};
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::collections::BinaryHeap;

mod map;
mod rows;

pub use map::HistoryMap;

pub use ardia_browsing_core::history::MAX_VISIT_TIMES;

pub const MAX_ENTRIES: usize = 100_000;
const TOP_K_HEAP_MAX: usize = 256;

struct TopVisit<'a> {
    last_visit: Millis,
    idx: usize,
    entry: &'a HistoryEntry,
}

impl PartialEq for TopVisit<'_> {
    fn eq(&self, other: &Self) -> bool {
        self.last_visit == other.last_visit && self.idx == other.idx
    }
}

impl Eq for TopVisit<'_> {}

impl PartialOrd for TopVisit<'_> {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for TopVisit<'_> {
    fn cmp(&self, other: &Self) -> Ordering {
        other
            .last_visit
            .cmp(&self.last_visit)
            .then_with(|| self.idx.cmp(&other.idx))
    }
}

fn contains_ascii_ci(haystack: &[u8], needle_lower: &[u8]) -> bool {
    let nlen = needle_lower.len();
    if nlen == 0 {
        return true;
    }
    if nlen > haystack.len() {
        return false;
    }
    let first = needle_lower[0];
    let tail = &needle_lower[1..];
    let end = haystack.len() - nlen;
    let mut pos = 0;
    if first.is_ascii_lowercase() {
        let upper = first - 32;
        while pos <= end {
            let Some(rel) = haystack[pos..=end]
                .iter()
                .position(|&b| b == first || b == upper)
            else {
                return false;
            };
            let at = pos + rel;
            if haystack[at + 1..at + nlen].eq_ignore_ascii_case(tail) {
                return true;
            }
            pos = at + 1;
        }
    } else {
        while pos <= end {
            let Some(rel) = haystack[pos..=end].iter().position(|&b| b == first) else {
                return false;
            };
            let at = pos + rel;
            if haystack[at + 1..at + nlen].eq_ignore_ascii_case(tail) {
                return true;
            }
            pos = at + 1;
        }
    }
    false
}

fn contains_ci(haystack: &str, needle_lower: &str, needle_is_ascii: bool) -> bool {
    if needle_is_ascii && haystack.is_ascii() {
        contains_ascii_ci(haystack.as_bytes(), needle_lower.as_bytes())
    } else {
        haystack.to_lowercase().contains(needle_lower)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryEntry {
    pub url: String,
    #[serde(default, deserialize_with = "json::lenient")]
    pub title: String,
    #[serde(default, deserialize_with = "json::lenient")]
    pub favicon: Option<String>,
    #[serde(default, deserialize_with = "json::lenient")]
    pub visits: u32,
    #[serde(default, deserialize_with = "json::millis")]
    pub last_visit: Millis,
    #[serde(
        default,
        skip_serializing_if = "Vec::is_empty",
        deserialize_with = "json::lenient"
    )]
    pub visit_times: Vec<Millis>,
}

impl HistoryEntry {
    pub fn row(&self) -> PageRow<'_> {
        PageRow {
            url: &self.url,
            title: &self.title,
            favicon: self.favicon.as_deref(),
            visits: self.visits,
            last_visit: self.last_visit,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct History {
    entries: Rows,
    dropped: Rows,
    unread: Option<Millis>,
    limit: usize,
}

impl Default for History {
    fn default() -> Self {
        Self {
            entries: Rows::default(),
            dropped: Rows::default(),
            unread: None,
            limit: MAX_ENTRIES,
        }
    }
}

#[derive(Default)]
pub struct HistoryDelta<'a> {
    pub changed: Vec<&'a HistoryEntry>,
    pub removed: Vec<&'a str>,
}

impl History {
    pub fn from_entries(entries: impl IntoIterator<Item = HistoryEntry>) -> Self {
        Self::within(MAX_ENTRIES, entries)
    }

    pub fn within(limit: usize, entries: impl IntoIterator<Item = HistoryEntry>) -> Self {
        let entries = entries.into_iter();
        let mut history = History {
            entries: Rows::with_capacity(entries.size_hint().0.min(limit)),
            limit,
            ..History::default()
        };
        for entry in entries {
            history.entries.insert(entry);
        }
        history.trim();
        history
    }

    pub fn loaded(
        limit: usize,
        mut newest_first: Vec<HistoryEntry>,
        unread: Option<Millis>,
        synced_since: Millis,
    ) -> Self {
        let synced = newest_first.partition_point(|entry| entry.last_visit >= synced_since);
        let kept = synced.max(limit).min(newest_first.len());
        let older = newest_first.get(kept).map(|entry| entry.last_visit);
        newest_first.truncate(kept);
        let mut history = Self::within(limit, newest_first);
        history.unread = unread.max(older);
        history
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn limit(&self) -> usize {
        self.limit
    }

    pub fn get(&self, url: &str) -> Option<&HistoryEntry> {
        self.entries.get(url)
    }

    pub fn dropped(&self, url: &str) -> Option<&HistoryEntry> {
        self.dropped.get(url)
    }

    pub fn leaves_out(&self, url: &str, last_visit: impl FnOnce() -> Option<Millis>) -> bool {
        self.dropped(url).is_some()
            || self
                .unread
                .is_some_and(|newest| last_visit().is_some_and(|at| at <= newest))
    }

    pub fn seen(&self, url: &str) -> Option<&HistoryEntry> {
        self.get(url).or_else(|| self.dropped(url))
    }

    pub fn all_seen(&self) -> impl Iterator<Item = &HistoryEntry> {
        self.entries().chain(self.dropped.values())
    }

    pub fn carry_unread(&mut self, from: &History) {
        self.unread = self.unread.max(from.unread);
    }

    pub fn carry_left_out(&mut self, from: &History) {
        self.carry_unread(from);
        for page in from.dropped.values() {
            if self.seen(&page.url).is_none() {
                self.dropped.insert(page.clone());
            }
        }
    }

    pub fn keeps_left_out_since(&self, old: &History) -> bool {
        self.unread == old.unread
            && self
                .dropped
                .changed_since(&old.dropped)
                .is_some_and(|delta| delta.removed.iter().all(|url| self.seen(url).is_some()))
    }

    pub fn changed_since<'a>(&'a self, old: &'a History) -> Option<HistoryDelta<'a>> {
        self.entries.changed_since(&old.entries)
    }

    pub fn upsert(&mut self, entry: HistoryEntry) {
        self.dropped.remove(&entry.url);
        self.entries.insert(entry);
        self.trim();
    }

    pub fn record_visit(&mut self, url: &str, title: &str, favicon: Option<&str>, at: Millis) {
        if url.is_empty() || crate::omnibox::url::is_javascript_url(url) {
            return;
        }
        if let Some(page) = self.dropped.take(url) {
            self.entries.insert(page);
        }
        let entry = if let Some(entry) = self.entries.get_mut_if(url, |_| true) {
            url.clone_into(&mut entry.url);
            entry
        } else {
            self.entries.insert(HistoryEntry {
                url: url.to_owned(),
                title: String::new(),
                favicon: None,
                visits: 0,
                last_visit: at,
                visit_times: Vec::new(),
            })
        };
        if !title.is_empty() {
            title.clone_into(&mut entry.title);
        }
        if favicon.is_some() {
            entry.favicon = favicon.map(str::to_owned);
        }
        entry.visits = entry.visits.saturating_add(1);
        entry.last_visit = entry.last_visit.max(at);
        entry.visit_times.push(at);
        let over = entry.visit_times.len().saturating_sub(MAX_VISIT_TIMES);
        entry.visit_times.drain(..over);
        self.trim();
    }

    pub fn set_title(&mut self, url: &str, title: &str) -> bool {
        let Some(entry) = self.entries.get_mut_if(url, |entry| entry.title != title) else {
            return false;
        };
        title.clone_into(&mut entry.title);
        true
    }

    pub fn update_visit_metadata(&mut self, url: &str, title: &str, favicon: Option<&str>) -> bool {
        let Some(entry) = self.entries.get_mut_if(url, |entry| {
            (!title.is_empty() && entry.title != title)
                || (favicon.is_some() && entry.favicon.as_deref() != favicon)
        }) else {
            return false;
        };
        if !title.is_empty() && entry.title != title {
            title.clone_into(&mut entry.title);
        }
        if favicon.is_some() && entry.favicon.as_deref() != favicon {
            entry.favicon = favicon.map(str::to_owned);
        }
        true
    }

    pub fn remove(&mut self, url: &str) -> bool {
        let dropped = self.dropped.remove(url);
        self.entries.remove(url) || dropped
    }

    pub fn remove_between(&mut self, from: Millis, to: Millis) -> usize {
        let before = self.len();
        let keep = |e: &HistoryEntry| e.last_visit < from || e.last_visit >= to;
        self.dropped.retain(keep);
        if from == Millis::MIN && self.unread.is_some_and(|newest| newest < to) {
            self.unread = None;
        }
        if !self.entries().any(keep) {
            self.entries = Rows::default();
            return before;
        }
        self.entries.retain(keep);
        before - self.entries.len()
    }

    pub fn clear(&mut self) {
        *self = History {
            limit: self.limit,
            ..History::default()
        };
    }

    fn trim(&mut self) {
        let len = self.entries.len();
        if len <= self.limit {
            return;
        }
        if len == self.limit + 1 {
            if let Some(oldest) = self.entries.remove_oldest() {
                self.dropped.insert(oldest);
            }
            return;
        }
        let mut order: Vec<(Millis, usize)> = self
            .entries
            .values()
            .enumerate()
            .map(|(i, e)| (e.last_visit, i))
            .collect();
        let cmp = |(va, ia): &(Millis, usize), (vb, ib): &(Millis, usize)| {
            vb.cmp(va).then_with(|| ia.cmp(ib))
        };
        let (_, &mut (cut_visit, cut_idx), _) = order.select_nth_unstable_by(self.limit, cmp);
        let mut idx = 0usize;
        let mut over = Vec::with_capacity(len - self.limit);
        self.entries.retain(|e| {
            let i = idx;
            idx += 1;
            let keep = e.last_visit > cut_visit || (e.last_visit == cut_visit && i < cut_idx);
            if !keep {
                over.push(e.clone());
            }
            keep
        });
        for page in over {
            self.dropped.insert(page);
        }
    }

    pub fn entries(&self) -> impl Iterator<Item = &HistoryEntry> {
        self.entries.values()
    }

    pub fn slots(&self) -> usize {
        self.entries.slots()
    }

    pub fn slot_of(&self, url: &str) -> Option<usize> {
        self.entries.slot_of(url)
    }

    pub fn entry_at(&self, slot: usize) -> Option<&HistoryEntry> {
        self.entries.entry_at(slot)
    }

    pub fn share(&self, slot: usize) -> Option<SharedEntry> {
        self.entries.share(slot)
    }

    pub fn entries_with_slots(&self) -> impl Iterator<Item = (usize, &HistoryEntry)> {
        self.entries.entries_with_slots()
    }

    pub fn rows(&self) -> impl Iterator<Item = PageRow<'_>> {
        self.entries.values().map(HistoryEntry::row)
    }

    pub fn recent(&self, limit: usize) -> Vec<&HistoryEntry> {
        self.recent_matching(limit, |_| true)
    }

    pub fn search(&self, text: &str, limit: usize) -> Vec<&HistoryEntry> {
        let needle = text.trim().to_lowercase();
        if needle.is_empty() {
            return self.recent(limit);
        }
        let needle_is_ascii = needle.is_ascii();
        self.recent_matching(limit, |e| {
            contains_ci(&e.url, &needle, needle_is_ascii)
                || contains_ci(&e.title, &needle, needle_is_ascii)
        })
    }

    fn recent_matching(
        &self,
        limit: usize,
        matches: impl Fn(&HistoryEntry) -> bool,
    ) -> Vec<&HistoryEntry> {
        if limit == 0 || self.is_empty() {
            return Vec::new();
        }
        if limit <= TOP_K_HEAP_MAX {
            let mut heap: BinaryHeap<TopVisit<'_>> = BinaryHeap::with_capacity(limit);
            for (idx, entry) in self.entries.values().enumerate() {
                if heap.len() == limit
                    && heap
                        .peek()
                        .is_some_and(|worst| entry.last_visit <= worst.last_visit)
                {
                    continue;
                }
                if !matches(entry) {
                    continue;
                }
                if heap.len() < limit {
                    heap.push(TopVisit {
                        last_visit: entry.last_visit,
                        idx,
                        entry,
                    });
                } else if let Some(mut worst) = heap.peek_mut() {
                    *worst = TopVisit {
                        last_visit: entry.last_visit,
                        idx,
                        entry,
                    };
                }
            }
            return heap
                .into_sorted_vec()
                .into_iter()
                .map(|t| t.entry)
                .collect();
        }
        let mut found: Vec<(Millis, usize, &HistoryEntry)> = self
            .entries
            .values()
            .enumerate()
            .filter(|(_, e)| matches(e))
            .map(|(i, e)| (e.last_visit, i, e))
            .collect();
        let cmp = |(va, ia, _): &(Millis, usize, &HistoryEntry),
                   (vb, ib, _): &(Millis, usize, &HistoryEntry)| {
            vb.cmp(va).then_with(|| ia.cmp(ib))
        };
        if limit < found.len() {
            found.select_nth_unstable_by(limit, cmp);
            found.truncate(limit);
        }
        found.sort_unstable_by(cmp);
        found.into_iter().map(|(_, _, e)| e).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ardia_browsing_core::history::DAY_MS;

    const NOW: Millis = 1_795_656_501_578;

    #[test]
    fn visits_accumulate_per_page_and_keep_recent_times() {
        let mut history = History::default();
        for i in 0..60 {
            history.record_visit("https://a.example/x#frag", "A", None, NOW - i);
        }
        history.record_visit(
            "https://a.example/x",
            "",
            Some("https://a.example/f.ico"),
            NOW + 1,
        );
        let entry = history.get("https://a.example/x").unwrap();
        assert_eq!(entry.visits, 61);
        assert_eq!(entry.title, "A");
        assert_eq!(entry.visit_times.len(), MAX_VISIT_TIMES);
        assert_eq!(entry.last_visit, NOW + 1);
        assert_eq!(history.len(), 1);
        history.record_visit("javascript:alert(1)", "x", None, NOW);
        history.record_visit("", "x", None, NOW);
        assert_eq!(history.len(), 1);
    }

    #[test]
    fn metadata_updates_share_unchanged_rows_and_preserve_older_snapshots() {
        let mut history = History::default();
        let url = "https://example.org/";
        history.record_visit(url, "First", Some("one"), NOW);
        let before = history.clone();
        assert!(!history.update_visit_metadata(url, "", Some("one")));
        assert!(!history.update_visit_metadata(url, "First", None));
        assert!(std::ptr::eq(
            history.get(url).unwrap(),
            before.get(url).unwrap()
        ));
        assert!(history.update_visit_metadata(url, "Second", None));
        assert!(history.update_visit_metadata(url, "", Some("two")));
        let updated = history.get(url).unwrap();
        let original = before.get(url).unwrap();
        assert_eq!(updated.title, "Second");
        assert_eq!(updated.favicon.as_deref(), Some("two"));
        assert_eq!(original.title, "First");
        assert_eq!(original.favicon.as_deref(), Some("one"));
        assert_eq!(updated.visit_times, original.visit_times);
    }

    fn visited(page: usize, at: Millis) -> HistoryEntry {
        HistoryEntry {
            url: format!("https://p{page}.example/"),
            title: "Page".into(),
            favicon: None,
            visits: 1,
            last_visit: at,
            visit_times: vec![at],
        }
    }

    fn dropped_of(history: &History) -> Vec<usize> {
        let left_out = |page: &usize| history.dropped(&visited(*page, 0).url).is_some();
        (0..8).filter(left_out).collect()
    }

    #[test]
    fn a_page_over_the_limit_is_on_record_until_it_returns_or_is_deleted() {
        let pages = |from: usize| (from..6).map(|page| visited(page, page as Millis));
        let mut history = History::within(3, pages(0));
        assert_eq!((history.len(), dropped_of(&history)), (3, vec![0, 1, 2]));
        history.record_visit("https://p0.example", "", None, 10);
        assert_eq!(dropped_of(&history), [1, 2, 3]);
        assert!(history.remove("https://p1.example/"));
        assert_eq!((history.len(), dropped_of(&history)), (3, vec![2, 3]));
        assert_eq!(history.remove_between(2, 3), 0);
        assert_eq!(dropped_of(&history), [3]);
        assert_eq!(history.remove_between(4, 11), 3);
        assert_eq!((history.len(), dropped_of(&history)), (0, vec![3]));
        history.clear();
        assert_eq!(history, History::within(3, []));
    }

    #[test]
    fn a_dropped_page_that_returns_keeps_its_earlier_visits() {
        let full = History::within(2, [5, 6, 7].map(|at| visited(at as usize, at)));
        for (at, times) in [(1, [5, 1]), (9, [5, 9])] {
            let mut history = full.clone();
            history.record_visit("https://p5.example/", "", None, at);
            let page = history.seen("https://p5.example/").unwrap();
            assert_eq!((page.visits, page.last_visit), (2, at.max(5)));
            assert_eq!(
                (page.title.as_str(), &page.visit_times[..]),
                ("Page", &times[..])
            );
            assert_eq!(history.dropped(&page.url).is_some(), at == 1);
        }
    }

    #[test]
    fn a_loaded_history_records_what_it_did_not_list_or_read() {
        let newest_first = || (0..6).rev().map(|page| visited(page, page as Millis));
        let load = |unread, since| History::loaded(2, newest_first().collect(), unread, since);
        let left_out = |history: &History| {
            let known =
                |page: &usize| history.leaves_out("https://x.example/", || Some(*page as Millis));
            (
                dropped_of(history),
                (0..6).filter(known).collect::<Vec<_>>(),
            )
        };
        assert_eq!(left_out(&load(None, 0)), (vec![0, 1, 2, 3], vec![]));
        assert_eq!(left_out(&load(None, 2)), (vec![2, 3], vec![0, 1]));
        assert_eq!(left_out(&load(None, 9)), (vec![], vec![0, 1, 2, 3]));
        assert_eq!(left_out(&load(Some(0), 0)), (vec![0, 1, 2, 3], vec![0]));
        let mut cleared = load(None, 9);
        cleared.remove_between(3, 9);
        assert_eq!(left_out(&cleared).1, [0, 1, 2, 3]);
        cleared.remove_between(Millis::MIN, 9);
        assert_eq!(left_out(&cleared), (vec![], vec![]));
    }

    #[test]
    fn a_rebuilt_history_keeps_the_record_but_not_pages_it_lists() {
        let old = History::within(2, (0..5).map(|page| visited(page, page as Millis)));
        let mut next = History::within(2, [visited(1, 9), visited(6, 8)]);
        next.carry_left_out(&old);
        assert_eq!(dropped_of(&next), [0, 2]);
        assert_eq!((next.len(), next.all_seen().count()), (2, 4));
        assert_eq!(next.seen("https://p1.example/").unwrap().last_visit, 9);
    }

    #[test]
    fn a_page_deleted_from_the_record_is_noticed_and_one_visited_again_is_not() {
        let before = History::within(2, (0..6).map(|page| visited(page, page as Millis)));
        let after = |change: &dyn Fn(&mut History)| {
            let mut next = before.clone();
            change(&mut next);
            next.keeps_left_out_since(&before)
        };
        assert!(after(&|_| {}));
        assert!(after(&|next| next.record_visit(
            "https://p7.example/",
            "",
            None,
            9
        )));
        assert!(after(&|next| next.record_visit(
            "https://p0.example/",
            "",
            None,
            9
        )));
        assert!(!after(&|next| {
            next.remove("https://p0.example/");
        }));
        assert!(!after(&|next| {
            next.remove("https://p0.example/");
            next.record_visit("https://p7.example/", "", None, 9);
        }));
    }

    #[test]
    fn search_and_removal_by_time_find_the_right_entries() {
        let fresh = HistoryEntry {
            url: "a".into(),
            title: String::new(),
            favicon: None,
            visits: 5,
            last_visit: NOW,
            visit_times: vec![NOW],
        };
        let stale = HistoryEntry {
            last_visit: NOW - 200 * DAY_MS,
            visit_times: vec![NOW - 200 * DAY_MS],
            ..fresh.clone()
        };
        let mut history = History::from_entries([
            stale,
            HistoryEntry {
                url: "b".into(),
                ..fresh
            },
        ]);
        assert_eq!(history.search("B", 5).len(), 1);
        assert_eq!(
            history.remove_between(NOW - 300 * DAY_MS, NOW - 100 * DAY_MS),
            1
        );
        assert!(history.remove("b"));
        assert!(history.is_empty());
    }
}
