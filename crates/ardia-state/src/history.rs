use crate::json;
use crate::model::Millis;
use crate::omnibox::suggest::{PageRow, page_key};
use indexmap::IndexMap;
use serde::{Deserialize, Serialize};

pub const MAX_ENTRIES: usize = 100_000;
pub const MAX_VISIT_TIMES: usize = 50;
const DAY_MS: i64 = 86_400_000;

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
    pub fn frecency(&self, now: Millis) -> f64 {
        let weight = |at: Millis| match now.saturating_sub(at) / DAY_MS {
            0..=3 => 100.0,
            4..=13 => 70.0,
            14..=30 => 50.0,
            31..=89 => 30.0,
            _ => 10.0,
        };
        let single = [self.last_visit];
        let samples: &[Millis] = if self.visit_times.is_empty() {
            &single
        } else {
            &self.visit_times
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
    entries: IndexMap<String, HistoryEntry>,
}

impl History {
    pub fn from_entries(entries: impl IntoIterator<Item = HistoryEntry>) -> Self {
        let mut history = History::default();
        for entry in entries {
            history.entries.insert(page_key(&entry.url), entry);
        }
        history.trim();
        history
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn get(&self, url: &str) -> Option<&HistoryEntry> {
        self.entries.get(&page_key(url))
    }

    pub fn record_visit(&mut self, url: &str, title: &str, favicon: Option<&str>, at: Millis) {
        if url.is_empty() || crate::omnibox::url::is_javascript_url(url) {
            return;
        }
        let key = page_key(url);
        let entry = self.entries.entry(key).or_insert_with(|| HistoryEntry {
            url: url.to_owned(),
            title: String::new(),
            favicon: None,
            visits: 0,
            last_visit: at,
            visit_times: Vec::new(),
        });
        entry.url = url.to_owned();
        if !title.is_empty() {
            entry.title = title.to_owned();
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
        match self.entries.get_mut(&page_key(url)) {
            Some(entry) if entry.title != title => {
                entry.title = title.to_owned();
                true
            }
            _ => false,
        }
    }

    pub fn remove(&mut self, url: &str) -> bool {
        self.entries.shift_remove(&page_key(url)).is_some()
    }

    pub fn remove_between(&mut self, from: Millis, to: Millis) -> usize {
        let before = self.entries.len();
        self.entries
            .retain(|_, e| e.last_visit < from || e.last_visit >= to);
        before - self.entries.len()
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }

    fn trim(&mut self) {
        if self.entries.len() <= MAX_ENTRIES {
            return;
        }
        if self.entries.len() == MAX_ENTRIES + 1 {
            let mut oldest_idx = 0usize;
            let mut oldest_visit = Millis::MAX;
            for (idx, (_, entry)) in self.entries.iter().enumerate() {
                if entry.last_visit <= oldest_visit {
                    oldest_visit = entry.last_visit;
                    oldest_idx = idx;
                }
            }
            self.entries.swap_remove_index(oldest_idx);
            return;
        }
        self.entries
            .sort_by(|_, a, _, b| b.last_visit.cmp(&a.last_visit));
        self.entries.truncate(MAX_ENTRIES);
    }

    pub fn entries(&self) -> impl Iterator<Item = &HistoryEntry> {
        self.entries.values()
    }

    pub fn rows(&self) -> impl Iterator<Item = PageRow<'_>> {
        self.entries.values().map(HistoryEntry::row)
    }

    pub fn recent(&self, limit: usize) -> Vec<&HistoryEntry> {
        if limit == 0 || self.entries.is_empty() {
            return Vec::new();
        }
        if limit >= self.entries.len() {
            let mut list: Vec<&HistoryEntry> = self.entries.values().collect();
            list.sort_by_key(|e| std::cmp::Reverse(e.last_visit));
            return list;
        }
        let mut heap: std::collections::BinaryHeap<TopByVisit<'_>> =
            std::collections::BinaryHeap::with_capacity(limit);
        for (idx, entry) in self.entries.values().enumerate() {
            if heap.len() < limit {
                heap.push(TopByVisit {
                    last_visit: entry.last_visit,
                    idx,
                    entry,
                });
            } else if let Some(mut worst) = heap.peek_mut()
                && entry.last_visit > worst.last_visit
            {
                *worst = TopByVisit {
                    last_visit: entry.last_visit,
                    idx,
                    entry,
                };
            }
        }
        heap.into_sorted_vec()
            .into_iter()
            .map(|item| item.entry)
            .collect()
    }

    pub fn top_sites(&self, limit: usize, now: Millis) -> Vec<&HistoryEntry> {
        if limit == 0 || self.entries.is_empty() {
            return Vec::new();
        }
        if limit >= self.entries.len() {
            let mut scored: Vec<(f64, usize, &HistoryEntry)> = self
                .entries
                .values()
                .enumerate()
                .map(|(i, e)| (e.frecency(now), i, e))
                .collect();
            scored.sort_unstable_by(|a, b| b.0.total_cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
            return scored.into_iter().map(|(_, _, e)| e).collect();
        }
        let mut heap: std::collections::BinaryHeap<TopByScore<'_>> =
            std::collections::BinaryHeap::with_capacity(limit);
        for (idx, entry) in self.entries.values().enumerate() {
            let score = entry.frecency(now);
            if heap.len() < limit {
                heap.push(TopByScore { score, idx, entry });
            } else if let Some(mut worst) = heap.peek_mut()
                && score.total_cmp(&worst.score) == std::cmp::Ordering::Greater
            {
                *worst = TopByScore { score, idx, entry };
            }
        }
        heap.into_sorted_vec()
            .into_iter()
            .map(|item| item.entry)
            .collect()
    }

    pub fn search(&self, text: &str, limit: usize) -> Vec<&HistoryEntry> {
        let needle = text.trim().to_lowercase();
        if needle.is_empty() {
            return self.recent(limit);
        }
        if limit == 0 || self.entries.is_empty() {
            return Vec::new();
        }
        let ascii_needle = needle.is_ascii().then_some(needle.as_bytes());
        let matches = |e: &HistoryEntry| match ascii_needle {
            Some(bytes) => {
                let url_hit = if e.url.is_ascii() {
                    contains_ascii_ci(e.url.as_bytes(), bytes)
                } else {
                    e.url.to_lowercase().contains(&needle)
                };
                url_hit
                    || if e.title.is_ascii() {
                        contains_ascii_ci(e.title.as_bytes(), bytes)
                    } else {
                        e.title.to_lowercase().contains(&needle)
                    }
            }
            None => {
                e.url.to_lowercase().contains(&needle) || e.title.to_lowercase().contains(&needle)
            }
        };
        if limit >= self.entries.len() {
            let mut found: Vec<&HistoryEntry> =
                self.entries.values().filter(|e| matches(e)).collect();
            found.sort_by_key(|e| std::cmp::Reverse(e.last_visit));
            return found;
        }
        let mut heap: std::collections::BinaryHeap<TopByVisit<'_>> =
            std::collections::BinaryHeap::with_capacity(limit);
        for (idx, entry) in self.entries.values().enumerate() {
            if heap.len() == limit && entry.last_visit <= heap.peek().unwrap().last_visit {
                continue;
            }
            if !matches(entry) {
                continue;
            }
            if heap.len() < limit {
                heap.push(TopByVisit {
                    last_visit: entry.last_visit,
                    idx,
                    entry,
                });
            } else if let Some(mut worst) = heap.peek_mut() {
                *worst = TopByVisit {
                    last_visit: entry.last_visit,
                    idx,
                    entry,
                };
            }
        }
        heap.into_sorted_vec()
            .into_iter()
            .map(|item| item.entry)
            .collect()
    }
}

struct TopByVisit<'a> {
    last_visit: Millis,
    idx: usize,
    entry: &'a HistoryEntry,
}

impl PartialEq for TopByVisit<'_> {
    fn eq(&self, other: &Self) -> bool {
        self.last_visit == other.last_visit && self.idx == other.idx
    }
}

impl Eq for TopByVisit<'_> {}

impl Ord for TopByVisit<'_> {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        other
            .last_visit
            .cmp(&self.last_visit)
            .then_with(|| self.idx.cmp(&other.idx))
    }
}

impl PartialOrd for TopByVisit<'_> {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

struct TopByScore<'a> {
    score: f64,
    idx: usize,
    entry: &'a HistoryEntry,
}

impl PartialEq for TopByScore<'_> {
    fn eq(&self, other: &Self) -> bool {
        self.score.total_cmp(&other.score) == std::cmp::Ordering::Equal && self.idx == other.idx
    }
}

impl Eq for TopByScore<'_> {}

impl Ord for TopByScore<'_> {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        other
            .score
            .total_cmp(&self.score)
            .then_with(|| self.idx.cmp(&other.idx))
    }
}

impl PartialOrd for TopByScore<'_> {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

fn contains_ascii_ci(haystack: &[u8], needle_lower: &[u8]) -> bool {
    let n = needle_lower.len();
    if n == 0 {
        return true;
    }
    if haystack.len() < n {
        return false;
    }
    let first = needle_lower[0];
    let first_upper = first.to_ascii_uppercase();
    let last = haystack.len() - n;
    let mut i = 0;
    while i <= last {
        let b = haystack[i];
        if (b == first || b == first_upper)
            && haystack[i + 1..i + n]
                .iter()
                .zip(&needle_lower[1..])
                .all(|(h, &t)| h.to_ascii_lowercase() == t)
        {
            return true;
        }
        i += 1;
    }
    false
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
    fn frecency_prefers_recent_frequent_pages() {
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
