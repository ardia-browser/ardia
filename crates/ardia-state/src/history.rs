use crate::json;
use crate::model::Millis;
use crate::omnibox::suggest::{PageRow, page_key};
use rows::Rows;
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashMap};

mod rows;

use ardia_browsing_core::history::DAY_MS;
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

struct TopFrecency<'a> {
    score: f64,
    idx: usize,
    entry: &'a HistoryEntry,
}

impl PartialEq for TopFrecency<'_> {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}

impl Eq for TopFrecency<'_> {}

impl PartialOrd for TopFrecency<'_> {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for TopFrecency<'_> {
    fn cmp(&self, other: &Self) -> Ordering {
        other
            .score
            .total_cmp(&self.score)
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
    #[serde(default, deserialize_with = "json::millis")]
    pub title_at: Millis,
    #[serde(
        default,
        skip_serializing_if = "Vec::is_empty",
        deserialize_with = "json::lenient"
    )]
    pub visit_times: Vec<Millis>,
}

impl HistoryEntry {
    pub fn frecency(&self, now: Millis) -> f64 {
        let weight = |at: Millis| {
            let diff = now - at;
            if diff <= -DAY_MS {
                10.0
            } else if diff < 4 * DAY_MS {
                100.0
            } else if diff < 14 * DAY_MS {
                70.0
            } else if diff < 31 * DAY_MS {
                50.0
            } else if diff < 90 * DAY_MS {
                30.0
            } else {
                10.0
            }
        };
        let fallback = [self.last_visit];
        let samples = if self.visit_times.is_empty() {
            fallback.as_slice()
        } else {
            self.visit_times.as_slice()
        };
        let mean = samples.iter().map(|&at| weight(at)).sum::<f64>() / samples.len() as f64;
        mean * f64::from(self.visits.max(1))
    }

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

#[derive(Clone, Debug, Default, PartialEq)]
pub struct History {
    entries: Rows,
    observed_titles: HashMap<String, PendingTitle>,
}

#[derive(Default)]
pub struct HistoryDelta<'a> {
    pub changed: Vec<&'a HistoryEntry>,
    pub removed: Vec<&'a str>,
}

#[derive(Clone, Debug, PartialEq)]
struct PendingTitle {
    title: String,
    title_at: Millis,
    last_visit: Option<Millis>,
}

impl History {
    pub fn from_entries(entries: impl IntoIterator<Item = HistoryEntry>) -> Self {
        let entries = entries.into_iter();
        let mut history = History {
            entries: Rows::with_capacity(entries.size_hint().0.min(MAX_ENTRIES)),
            observed_titles: HashMap::new(),
        };
        for entry in entries {
            history.entries.insert(entry);
        }
        history.trim();
        history
    }

    pub fn replace_entries(&mut self, entries: impl IntoIterator<Item = HistoryEntry>) {
        let observed_titles = self.observed_titles.clone();
        let mut replacement = Self::from_entries(entries);
        replacement.observed_titles = observed_titles.clone();
        for (key, pending) in observed_titles {
            if let Some(entry) = replacement.entries.get_mut_if(&key, |entry| {
                entry.title != pending.title || entry.title_at != pending.title_at
            }) {
                entry.title = pending.title;
                entry.title_at = pending.title_at;
            }
        }
        *self = replacement;
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn get(&self, url: &str) -> Option<&HistoryEntry> {
        self.entries.get(url)
    }

    pub fn changed_since<'a>(&'a self, old: &'a History) -> Option<HistoryDelta<'a>> {
        self.entries.changed_since(&old.entries)
    }

    pub fn upsert(&mut self, entry: HistoryEntry) {
        self.entries.insert(entry);
        self.trim();
    }

    pub fn has_pending_title(&self, url: &str) -> bool {
        self.observed_titles.contains_key(&page_key(url))
    }

    pub fn has_pending_titles(&self) -> bool {
        !self.observed_titles.is_empty()
    }

    pub fn commit_observed_titles(&mut self) -> bool {
        if self.observed_titles.is_empty() {
            return false;
        }
        self.observed_titles.clear();
        true
    }

    pub fn record_visit(&mut self, url: &str, title: &str, favicon: Option<&str>, at: Millis) {
        if url.is_empty() || crate::omnibox::url::is_javascript_url(url) {
            return;
        }
        let key = page_key(url);
        let observed_title = self.observed_titles.get_mut(&key).map(|pending| {
            if !title.is_empty() {
                if pending.title == title {
                    pending.title_at = pending.title_at.max(at);
                } else {
                    pending.title = title.to_owned();
                    pending.title_at = at;
                }
            }
            (pending.title.clone(), pending.title_at)
        });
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
                title_at: 0,
                visit_times: Vec::new(),
            })
        };
        if let Some((observed, title_at)) = observed_title {
            entry.title = observed;
            entry.title_at = title_at;
        } else if !title.is_empty() {
            if entry.title == title {
                entry.title_at = entry.title_at.max(at);
            } else {
                title.clone_into(&mut entry.title);
                entry.title_at = at;
            }
        }
        if favicon.is_some() {
            entry.favicon = favicon.map(str::to_owned);
        }
        entry.visits = entry.visits.saturating_add(1);
        entry.last_visit = entry.last_visit.max(at);
        entry.visit_times.push(at);
        let over = entry.visit_times.len().saturating_sub(MAX_VISIT_TIMES);
        entry.visit_times.drain(..over);
        let last_visit = entry.last_visit;
        if let Some(pending) = self.observed_titles.get_mut(&key) {
            pending.last_visit = Some(last_visit);
        }
        self.trim();
    }

    pub fn set_title(&mut self, url: &str, title: &str, at: Millis) -> bool {
        self.set_title_inner(url, title, at, false)
    }

    pub fn set_title_during_load(&mut self, url: &str, title: &str, at: Millis) -> bool {
        self.set_title_inner(url, title, at, true)
    }

    fn set_title_inner(
        &mut self,
        url: &str,
        title: &str,
        at: Millis,
        preserve_on_replace: bool,
    ) -> bool {
        let key = page_key(url);
        if preserve_on_replace {
            self.observed_titles.insert(
                key.clone(),
                PendingTitle {
                    title: title.to_owned(),
                    title_at: at,
                    last_visit: self.entries.get(&key).map(|entry| entry.last_visit),
                },
            );
        }
        let pending_removed = !preserve_on_replace && self.observed_titles.remove(&key).is_some();
        match self.entries.get_mut_if(url, |entry| entry.title != title) {
            Some(entry) => {
                entry.title = title.to_owned();
                entry.title_at = at;
                true
            }
            None => pending_removed,
        }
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
            entry.title_at = entry.last_visit;
        }
        if favicon.is_some() && entry.favicon.as_deref() != favicon {
            entry.favicon = favicon.map(str::to_owned);
        }
        true
    }

    pub fn remove(&mut self, url: &str) -> bool {
        self.observed_titles.remove(&page_key(url));
        self.entries.remove(url)
    }

    pub fn remove_between(&mut self, from: Millis, to: Millis) -> usize {
        let before = self.len();
        let keep = |e: &HistoryEntry| e.last_visit < from || e.last_visit >= to;
        if !self.entries().any(keep) {
            self.clear();
            return before;
        }
        self.observed_titles.retain(|key, pending| {
            self.entries.get(key).is_none_or(keep)
                && !pending.last_visit.is_some_and(|at| at >= from && at < to)
        });
        self.entries.retain(keep);
        before - self.entries.len()
    }

    pub fn clear(&mut self) {
        self.entries = Rows::default();
        self.observed_titles.clear();
    }

    fn trim(&mut self) {
        let len = self.entries.len();
        if len <= MAX_ENTRIES {
            return;
        }
        if len == MAX_ENTRIES + 1 {
            self.entries.remove_oldest();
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
        let (_, &mut (cut_visit, cut_idx), _) = order.select_nth_unstable_by(MAX_ENTRIES, cmp);
        let mut idx = 0usize;
        self.entries.retain(|e| {
            let i = idx;
            idx += 1;
            e.last_visit > cut_visit || (e.last_visit == cut_visit && i < cut_idx)
        });
    }

    pub fn entries(&self) -> impl Iterator<Item = &HistoryEntry> {
        self.entries.values()
    }

    pub fn rows(&self) -> impl Iterator<Item = PageRow<'_>> {
        self.entries.values().map(HistoryEntry::row)
    }

    pub fn recent(&self, limit: usize) -> Vec<&HistoryEntry> {
        self.recent_matching(limit, |_| true)
    }

    pub fn top_sites(&self, limit: usize, now: Millis) -> Vec<&HistoryEntry> {
        if limit == 0 || self.is_empty() {
            return Vec::new();
        }
        if limit <= TOP_K_HEAP_MAX {
            let mut heap: BinaryHeap<TopFrecency<'_>> = BinaryHeap::with_capacity(limit);
            for (idx, entry) in self.entries.values().enumerate() {
                let score = entry.frecency(now);
                if heap.len() < limit {
                    heap.push(TopFrecency { score, idx, entry });
                } else if heap
                    .peek()
                    .is_some_and(|worst| worst.score.total_cmp(&score).is_lt())
                    && let Some(mut worst) = heap.peek_mut()
                {
                    *worst = TopFrecency { score, idx, entry };
                }
            }
            return heap
                .into_sorted_vec()
                .into_iter()
                .map(|t| t.entry)
                .collect();
        }
        let mut list: Vec<(f64, usize, &HistoryEntry)> = self
            .entries
            .values()
            .enumerate()
            .map(|(i, e)| (e.frecency(now), i, e))
            .collect();
        let cmp = |(sa, ia, _): &(f64, usize, &HistoryEntry),
                   (sb, ib, _): &(f64, usize, &HistoryEntry)| {
            sb.total_cmp(sa).then_with(|| ia.cmp(ib))
        };
        if limit < list.len() {
            list.select_nth_unstable_by(limit, cmp);
            list.truncate(limit);
        }
        list.sort_unstable_by(cmp);
        list.into_iter().map(|(_, _, e)| e).collect()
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

    #[test]
    fn unchanged_visit_title_does_not_move_its_timestamp_backwards() {
        let url = "https://journal.example/";
        let mut history = History::default();
        history.record_visit(url, "Old", None, NOW + 50);
        assert!(history.set_title(url, "New", NOW + 100));
        history.record_visit(url, "New", None, NOW + 60);
        let entry = history.get(url).unwrap();
        assert_eq!(entry.title, "New");
        assert_eq!(entry.title_at, NOW + 100);
    }

    #[test]
    fn observed_title_survives_replacing_a_history_entry_with_a_newer_visit() {
        let url = "https://journal.example/";
        let mut history = History::from_entries([HistoryEntry {
            url: url.into(),
            title: "Old".into(),
            favicon: None,
            visits: 1,
            last_visit: 10,

            title_at: 10,
            visit_times: vec![10],
        }]);
        history.set_title_during_load(url, "New", 30);
        history.replace_entries([HistoryEntry {
            url: url.into(),
            title: "Old".into(),
            favicon: None,
            visits: 2,
            last_visit: 20,

            title_at: 20,
            visit_times: vec![10, 20],
        }]);
        let entry = history.get(url).unwrap();
        assert_eq!(entry.title, "New");
        assert_eq!(entry.last_visit, 20);
    }

    #[test]
    fn observed_title_survives_a_replacement_with_the_same_visit_time() {
        let url = "https://journal.example/";
        let mut history = History::from_entries([HistoryEntry {
            url: url.into(),
            title: "Old".into(),
            favicon: None,
            visits: 1,
            last_visit: 10,

            title_at: 10,
            visit_times: vec![10],
        }]);
        history.set_title_during_load(url, "New", 30);
        history.replace_entries([HistoryEntry {
            url: url.into(),
            title: "Old".into(),
            favicon: None,
            visits: 1,
            last_visit: 10,

            title_at: 10,
            visit_times: vec![10],
        }]);
        assert_eq!(history.get(url).unwrap().title, "New");
    }

    #[test]
    fn observed_title_is_applied_when_the_history_entry_arrives_later() {
        let url = "https://journal.example/";
        let mut history = History::default();
        history.set_title_during_load(url, "New", 30);
        history.replace_entries([HistoryEntry {
            url: url.into(),
            title: "Old".into(),
            favicon: None,
            visits: 1,
            last_visit: 10,

            title_at: 10,
            visit_times: vec![10],
        }]);
        assert_eq!(history.get(url).unwrap().title, "New");
    }

    #[test]
    fn observed_title_survives_a_replacement_that_omits_its_entry() {
        let url = "https://journal.example/";
        let mut history = History::default();
        history.set_title_during_load(url, "New", 30);
        history.replace_entries(Vec::new());
        history.replace_entries([HistoryEntry {
            url: url.into(),
            title: "Old".into(),
            favicon: None,
            visits: 1,
            last_visit: 10,

            title_at: 10,
            visit_times: vec![10],
        }]);
        assert_eq!(history.get(url).unwrap().title, "New");
    }

    #[test]
    fn removing_one_visit_range_keeps_unrelated_observed_titles() {
        let removed_url = "https://removed.example/";
        let kept_url = "https://kept.example/";
        let mut history = History::from_entries([
            HistoryEntry {
                url: removed_url.into(),
                title: "Old removed".into(),
                favicon: None,
                visits: 1,
                last_visit: 10,

                title_at: 10,
                visit_times: vec![10],
            },
            HistoryEntry {
                url: kept_url.into(),
                title: "Old kept".into(),
                favicon: None,
                visits: 1,
                last_visit: 20,

                title_at: 20,
                visit_times: vec![20],
            },
        ]);
        history.set_title_during_load(removed_url, "New removed", 30);
        history.set_title_during_load(kept_url, "New kept", 30);
        history.remove_between(0, 15);
        history.replace_entries([
            HistoryEntry {
                url: removed_url.into(),
                title: "Old removed".into(),
                favicon: None,
                visits: 1,
                last_visit: 10,

                title_at: 10,
                visit_times: vec![10],
            },
            HistoryEntry {
                url: kept_url.into(),
                title: "Old kept".into(),
                favicon: None,
                visits: 1,
                last_visit: 20,

                title_at: 20,
                visit_times: vec![20],
            },
        ]);
        assert_eq!(history.get(removed_url).unwrap().title, "Old removed");
        let kept = history.get(kept_url).unwrap();
        assert_eq!(kept.title, "New kept");
    }

    #[test]
    fn later_visit_title_is_not_held_back_after_the_load_replacement() {
        let url = "https://journal.example/";
        let mut history = History::default();
        history.set_title_during_load(url, "New", 30);
        history.replace_entries([HistoryEntry {
            url: url.into(),
            title: "Old".into(),
            favicon: None,
            visits: 1,
            last_visit: 10,

            title_at: 10,
            visit_times: vec![10],
        }]);
        history.record_visit(url, "Later", None, 20);
        assert_eq!(history.get(url).unwrap().title, "Later");
    }

    #[test]
    fn newer_visit_title_updates_the_pending_title_timestamp() {
        let url = "https://journal.example/";
        let mut history = History::from_entries([HistoryEntry {
            url: url.into(),
            title: "Old".into(),
            favicon: None,
            visits: 1,
            last_visit: NOW + 10,
            title_at: NOW + 10,
            visit_times: vec![NOW + 10],
        }]);
        history.set_title_during_load(url, "Observed", NOW + 20);
        history.record_visit(url, "Later", None, NOW + 30);
        assert_eq!(history.get(url).unwrap().title, "Later");
        assert_eq!(history.get(url).unwrap().title_at, NOW + 30);
        history.replace_entries([HistoryEntry {
            url: url.into(),
            title: "Old".into(),
            favicon: None,
            visits: 2,
            last_visit: NOW + 30,
            title_at: NOW + 30,
            visit_times: vec![NOW + 10, NOW + 30],
        }]);
        let entry = history.get(url).unwrap();
        assert_eq!(entry.title, "Later");
        assert_eq!(entry.title_at, NOW + 30);
    }

    #[test]
    fn committing_observed_titles_retires_the_load_overlay() {
        let url = "https://journal.example/";
        let mut history = History::from_entries([HistoryEntry {
            url: url.into(),
            title: "New".into(),
            favicon: None,
            visits: 1,
            last_visit: 10,

            title_at: 10,
            visit_times: vec![10],
        }]);
        history.set_title_during_load(url, "New", 30);
        assert!(history.has_pending_titles());
        assert!(history.commit_observed_titles());
        assert!(!history.has_pending_titles());
        assert!(!history.commit_observed_titles());
    }

    #[test]
    fn later_visit_title_updates_a_pending_title_after_an_empty_replacement() {
        let url = "https://journal.example/";
        let mut history = History::default();
        history.set_title_during_load(url, "New", 30);
        history.replace_entries(Vec::new());
        history.record_visit(url, "Later", None, 20);
        assert_eq!(history.get(url).unwrap().title, "Later");
    }

    #[test]
    fn frecency_prefers_recent_frequent_pages() {
        let fresh = HistoryEntry {
            url: "a".into(),
            title: String::new(),
            favicon: None,
            visits: 5,
            last_visit: NOW,
            title_at: 0,
            visit_times: vec![NOW],
        };
        let stale = HistoryEntry {
            last_visit: NOW - 200 * DAY_MS,
            visit_times: vec![NOW - 200 * DAY_MS],
            ..fresh.clone()
        };
        assert!(fresh.frecency(NOW) > stale.frecency(NOW));
        let mut history = History::from_entries([
            stale,
            HistoryEntry {
                url: "b".into(),
                ..fresh
            },
        ]);
        assert_eq!(history.top_sites(1, NOW)[0].url, "b");
        assert_eq!(history.search("B", 5).len(), 1);
        assert_eq!(
            history.remove_between(NOW - 300 * DAY_MS, NOW - 100 * DAY_MS),
            1
        );
        assert!(history.remove("b"));
        assert!(history.is_empty());
    }
}
