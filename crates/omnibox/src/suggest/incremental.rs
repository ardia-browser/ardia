use super::{
    Candidate, Millis, PageRow, SavedRow, SuggestionIndex, log_visits, page_key, plain_fragment,
};
use std::cmp::Reverse;
use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(super) enum Rank {
    Start,
    Visit(Reverse<Millis>, Arc<str>),
    Bookmark(usize),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct IncrementalIndex {
    pub ranking: SuggestionIndex,
    history: HashMap<Arc<str>, HistoryEntry>,
    recent: BTreeSet<Rank>,
    by_key: BTreeSet<(Arc<str>, Rank)>,
    by_slash: BTreeSet<(Arc<str>, Rank)>,
    marks: Vec<Candidate>,
    mark_of: HashMap<Arc<str>, (usize, usize)>,
}

#[derive(Clone, Debug, PartialEq)]
struct HistoryEntry {
    row: SavedRow,
    last_visit: Millis,
    key: Arc<str>,
    slash: Arc<str>,
}

impl HistoryEntry {
    fn rank(&self) -> Rank {
        Rank::Visit(Reverse(self.last_visit), self.row.url.clone())
    }
}

impl IncrementalIndex {
    pub fn build<'a>(
        history: impl IntoIterator<Item = PageRow<'a>>,
        bookmarks: impl IntoIterator<Item = PageRow<'a>>,
    ) -> Self {
        let mut index = Self::default();
        index.ranking.order = Some(Vec::new());
        for b in bookmarks {
            let saved = SavedRow::of(&b);
            let mut c = Candidate::from_saved(&saved, 0, saved.key());
            c.bookmarked = true;
            c.visits = 0;
            c.visit_score = 0.0;
            index.ranking.marks_at.entry(saved.slash()).or_insert(saved);
            let at = index.marks.len();
            index.mark_of.entry(c.key.clone()).or_insert((at, at)).1 = at;
            index.marks.push(c);
        }
        for row in history {
            if !index.history.contains_key(row.url) {
                index.insert(row);
            }
        }
        for rank in &index.recent {
            let Rank::Visit(_, url) = rank else { continue };
            let Some(entry) = index.history.get(url) else {
                continue;
            };
            index
                .ranking
                .visits_at
                .entry(entry.slash.clone())
                .or_insert_with(|| entry.row.clone());
            if !index.ranking.by_key.contains_key(&entry.key) {
                let c = index.history_candidate(entry);
                index.ranking.push_ranked(c, rank.clone());
            }
        }
        for (at, mark) in index.marks.iter().enumerate() {
            if !index.ranking.by_key.contains_key(&mark.key) {
                index.ranking.push_ranked(mark.clone(), Rank::Bookmark(at));
            }
        }
        index
    }

    fn insert(&mut self, row: PageRow<'_>) {
        let saved = SavedRow::of(&row);
        let entry = HistoryEntry {
            key: saved.key(),
            slash: saved.slash(),
            row: saved,
            last_visit: row.last_visit,
        };
        let rank = entry.rank();
        self.recent.insert(rank.clone());
        self.by_key.insert((entry.key.clone(), rank.clone()));
        self.by_slash.insert((entry.slash.clone(), rank));
        self.history.insert(entry.row.url.clone(), entry);
    }

    fn remove(&mut self, url: &str) -> Option<HistoryEntry> {
        let entry = self.history.remove(url)?;
        let rank = entry.rank();
        self.recent.remove(&rank);
        self.by_key.remove(&(entry.key.clone(), rank.clone()));
        self.by_slash.remove(&(entry.slash.clone(), rank));
        Some(entry)
    }

    fn first(&self, rows: &BTreeSet<(Arc<str>, Rank)>, key: &Arc<str>) -> Option<&HistoryEntry> {
        let (found, Rank::Visit(_, url)) = rows.range((key.clone(), Rank::Start)..).next()? else {
            return None;
        };
        (found == key).then(|| self.history.get(url)).flatten()
    }

    fn preferred_for_key(&self, key: &Arc<str>) -> Option<&HistoryEntry> {
        let mut first = None;
        for (found, rank) in self.by_key.range((key.clone(), Rank::Start)..) {
            if found != key {
                break;
            }
            let Rank::Visit(_, url) = rank else {
                continue;
            };
            let Some(entry) = self.history.get(url) else {
                continue;
            };
            if plain_fragment(&entry.row.url).is_empty() {
                return Some(entry);
            }
            if first.is_none() {
                first = Some(entry);
            }
        }
        first
    }

    fn key_visits(&self, key: &Arc<str>) -> u32 {
        self.by_key
            .range((key.clone(), Rank::Start)..)
            .take_while(|(found, _)| found == key)
            .filter_map(|(_, rank)| match rank {
                Rank::Visit(_, url) => self.history.get(url).map(|entry| entry.row.visits),
                _ => None,
            })
            .fold(0u32, u32::saturating_add)
    }

    pub fn update_history(&mut self, url: &str, row: Option<PageRow<'_>>, limit: usize) -> bool {
        let boundary = (self.history.len() >= limit)
            .then(|| self.recent.last().cloned())
            .flatten();
        let mut changed = Vec::with_capacity(2);
        if let Some(gone) = self.remove(url) {
            changed.push((gone.key, gone.slash));
        }
        if let Some(row) = row.filter(|row| row.url == url) {
            self.insert(row);
            let Some(added) = self.history.get(url) else {
                return false;
            };
            changed.push((added.key.clone(), added.slash.clone()));
        }
        self.finish_update(changed, boundary, limit)
    }

    pub fn update_page(&mut self, url: &str, row: Option<PageRow<'_>>, limit: usize) -> bool {
        let boundary = (self.history.len() >= limit)
            .then(|| self.recent.last().cloned())
            .flatten();
        let target_key: Arc<str> = page_key(url).into();
        if row.is_some_and(|row| page_key(row.url) != target_key.as_ref()) {
            return false;
        }
        let existing: Vec<Arc<str>> = self
            .by_key
            .range((target_key.clone(), Rank::Start)..)
            .take_while(|(found, _)| found == &target_key)
            .filter_map(|(_, rank)| match rank {
                Rank::Visit(_, url) => Some(url.clone()),
                _ => None,
            })
            .collect();
        let mut changed = Vec::with_capacity(existing.len() + 1);
        for old_url in existing {
            if let Some(gone) = self.remove(&old_url) {
                changed.push((gone.key, gone.slash));
            }
        }
        if let Some(row) = row {
            let inserted_url = row.url;
            self.insert(row);
            let Some(added) = self.history.get(inserted_url) else {
                return false;
            };
            changed.push((added.key.clone(), added.slash.clone()));
        }
        self.finish_update(changed, boundary, limit)
    }

    fn finish_update(
        &mut self,
        mut changed: Vec<(Arc<str>, Arc<str>)>,
        boundary: Option<Rank>,
        limit: usize,
    ) -> bool {
        while self.history.len() > limit {
            let Some(Rank::Visit(_, last)) = self.recent.last().cloned() else {
                break;
            };
            let Some(gone) = self.remove(&last) else {
                return false;
            };
            changed.push((gone.key, gone.slash));
        }
        let mut keys = Vec::with_capacity(changed.len());
        let mut slashes = Vec::with_capacity(changed.len());
        for (key, slash) in changed {
            keys.push(key);
            slashes.push(slash);
        }
        slashes.sort_unstable();
        slashes.dedup();
        for slash in slashes {
            let visit = self.first(&self.by_slash, &slash).map(|e| e.row.clone());
            if let Some(row) = visit {
                self.ranking.visits_at.insert(slash, row);
            } else {
                self.ranking.visits_at.remove(&slash);
            }
        }
        keys.sort_unstable();
        keys.dedup();
        for key in keys {
            if self.ranking.remove_ranked(&key).is_none() {
                return false;
            }
            if let Some(first) = self.first(&self.by_key, &key) {
                let c = self.history_candidate(first);
                let rank = first.rank();
                self.ranking.push_ranked(c, rank);
            } else if let Some(&(at, _)) = self.mark_of.get(&key) {
                let Some(mark) = self.marks.get(at) else {
                    return false;
                };
                self.ranking.push_ranked(mark.clone(), Rank::Bookmark(at));
            }
        }
        if let Some(Rank::Visit(_, url)) = self.recent.first() {
            let Some(&at) = self
                .history
                .get(url)
                .and_then(|entry| self.ranking.by_key.get(&entry.key))
            else {
                return false;
            };
            if self.ranking.swap_ranked(0, at).is_none() {
                return false;
            }
        }
        boundary.is_none_or(|end| {
            limit == 0
                || (self.history.len() == limit
                    && self.recent.last().is_some_and(|last| *last <= end))
        })
    }

    fn history_candidate(&self, first: &HistoryEntry) -> Candidate {
        let chosen = self.preferred_for_key(&first.key).unwrap_or(first);
        let mut c = Candidate::from_saved(&chosen.row, first.last_visit, chosen.key.clone());
        c.visits = self.key_visits(&chosen.key);
        c.visit_score = log_visits(c.visits);
        if let Some(mark) = self
            .mark_of
            .get(&chosen.key)
            .and_then(|&(_, at)| self.marks.get(at))
        {
            c.merge_mark(mark, &chosen.slash);
        }
        c
    }
}

impl SuggestionIndex {
    fn push_ranked(&mut self, c: Candidate, rank: Rank) {
        self.order.get_or_insert_default().push(rank);
        self.push(c);
    }

    fn swap_ranked(&mut self, a: usize, b: usize) -> Option<()> {
        if a == b {
            return Some(());
        }
        let [left, right] = self.pages.get_disjoint_mut([a, b]).ok()?;
        let [first, second] = self.order.as_mut()?.get_disjoint_mut([a, b]).ok()?;
        std::mem::swap(left, right);
        std::mem::swap(first, second);
        for (at, c) in [(a, left), (b, right)] {
            self.by_key.insert(c.key.clone(), at);
            self.filters.set(at, c, false);
        }
        Some(())
    }

    fn remove_ranked(&mut self, key: &str) -> Option<()> {
        let Some(&at) = self.by_key.get(key) else {
            return Some(());
        };
        let last = self.len().checked_sub(1)?;
        self.swap_ranked(at, last)?;
        self.by_key.remove(key);
        self.filters.pop(last);
        self.order.as_mut()?.pop()?;
        let c = self.pages.pop()?;
        let count = self.hosts.get_mut(c.host_lower.as_str())?;
        *count = count.checked_sub(1)?;
        if *count == 0 {
            self.hosts.remove(c.host_lower.as_str());
        }
        Some(())
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use proptest::prelude::*;

    use super::*;

    const URLS: &[&str] = &[
        "https://a.example",
        "https://a.example/",
        "https://a.example/#top",
        "https://a.example/#/inbox",
        "https://b.example/docs",
        "https://b.example/docs/",
        "http://c.example/",
        "https://C.example/",
        "https://d.example/search?q=1",
        "https://e.example/a/b",
    ];
    const TITLES: &[&str] = &["", "Alpha", "Docs", "alpha"];

    #[derive(Clone, Debug)]
    enum Step {
        Visit {
            url: usize,
            title: usize,
            visits: u32,
            last_visit: Millis,
        },
        Forget {
            url: usize,
        },
    }

    fn step() -> impl Strategy<Value = Step> {
        prop_oneof![
            4 => (0..URLS.len(), 0..TITLES.len(), 1u32..6, 0i64..12).prop_map(
                |(url, title, visits, last_visit)| Step::Visit { url, title, visits, last_visit }
            ),
            1 => (0..URLS.len()).prop_map(|url| Step::Forget { url }),
        ]
    }

    type Saved = BTreeMap<&'static str, (&'static str, u32, Millis)>;

    fn rebuilt(saved: &Saved, marks: &[(usize, usize)], limit: usize) -> IncrementalIndex {
        let mut rows: Vec<PageRow<'_>> = saved
            .iter()
            .map(|(url, (title, visits, last_visit))| PageRow {
                url,
                title,
                favicon: None,
                visits: *visits,
                last_visit: *last_visit,
            })
            .collect();
        rows.sort_by(|a, b| b.last_visit.cmp(&a.last_visit).then(a.url.cmp(b.url)));
        rows.truncate(limit);
        IncrementalIndex::build(
            rows,
            marks.iter().map(|&(url, title)| PageRow {
                url: URLS[url],
                title: TITLES[title],
                favicon: None,
                visits: 0,
                last_visit: 0,
            }),
        )
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(512))]

        #[test]
        fn updating_one_page_at_a_time_matches_a_full_rebuild(
            marks in prop::collection::vec((0..URLS.len(), 0..TITLES.len()), 0..5),
            steps in prop::collection::vec(step(), 1..40),
            limit in 1usize..8,
        ) {
            let mut saved = Saved::new();
            let mut index = rebuilt(&saved, &marks, limit);
            for step in steps {
                let (url, row) = match step {
                    Step::Visit { url, title, visits, last_visit } => {
                        saved.insert(URLS[url], (TITLES[title], visits, last_visit));
                        (URLS[url], Some(PageRow {
                            url: URLS[url],
                            title: TITLES[title],
                            favicon: None,
                            visits,
                            last_visit,
                        }))
                    }
                    Step::Forget { url } => {
                        saved.remove(URLS[url]);
                        (URLS[url], None)
                    }
                };
                let expected = rebuilt(&saved, &marks, limit);
                if !index.update_history(url, row, limit) {
                    index = rebuilt(&saved, &marks, limit);
                }
                prop_assert_eq!(&index, &expected);
            }
        }
    }

    #[test]
    fn a_visit_to_a_known_page_needs_no_rebuild_at_the_cap() {
        let rows = [
            ("https://a.example/", 3),
            ("https://b.example/", 2),
            ("https://c.example/", 1),
        ];
        let mut index = IncrementalIndex::build(
            rows.iter().map(|&(url, last_visit)| PageRow {
                url,
                title: "",
                favicon: None,
                visits: 1,
                last_visit,
            }),
            Vec::new(),
        );
        let fresh = PageRow {
            url: "https://c.example/",
            title: "C",
            favicon: None,
            visits: 2,
            last_visit: 4,
        };
        assert!(index.update_history(fresh.url, Some(fresh), 3));
        assert_eq!(index.ranking.pages[0].url.as_ref(), "https://c.example/");
        assert_eq!(index.ranking.by_key.get("https://c.example"), Some(&0));
        assert!(!index.update_history("https://a.example/", None, 3));
    }

    fn page_key_summary<'a>(saved: &Saved, target_url: &str) -> Option<PageRow<'a>> {
        let target = page_key(target_url);
        let mut best_url: Option<(&'static str, Millis)> = None;
        let mut best_plain_url: Option<(&'static str, Millis)> = None;
        let mut best_title: Option<(&'static str, Millis, &'static str)> = None;
        let mut visits = 0u32;
        for (&url, &(title, count, last_visit)) in saved {
            if page_key(url) != target {
                continue;
            }
            visits = visits.saturating_add(count);
            if best_url.is_none_or(|(prev_url, prev_ms)| {
                last_visit > prev_ms || (last_visit == prev_ms && url < prev_url)
            }) {
                best_url = Some((url, last_visit));
            }
            if plain_fragment(url).is_empty()
                && best_plain_url.is_none_or(|(prev_url, prev_ms)| {
                    last_visit > prev_ms || (last_visit == prev_ms && url < prev_url)
                })
            {
                best_plain_url = Some((url, last_visit));
            }
            if !title.is_empty()
                && best_title.is_none_or(|(_, prev_ms, prev_url)| {
                    last_visit > prev_ms || (last_visit == prev_ms && url < prev_url)
                })
            {
                best_title = Some((title, last_visit, url));
            }
        }
        let (_, last_visit) = best_url?;
        let (url, _) = best_plain_url.or(best_url)?;
        Some(PageRow {
            url,
            title: best_title.map_or("", |(title, _, _)| title),
            favicon: None,
            visits,
            last_visit,
        })
    }

    fn rebuilt_by_page_key(
        saved: &Saved,
        marks: &[(usize, usize)],
        limit: usize,
    ) -> IncrementalIndex {
        let mut keys = Vec::new();
        for &url in saved.keys() {
            let key = page_key(url);
            if !keys.contains(&key) {
                keys.push(key);
            }
        }
        let mut rows: Vec<PageRow<'_>> = keys
            .iter()
            .filter_map(|key| page_key_summary(saved, key))
            .collect();
        rows.sort_by(|a, b| b.last_visit.cmp(&a.last_visit).then(a.url.cmp(b.url)));
        rows.truncate(limit);
        IncrementalIndex::build(
            rows,
            marks.iter().map(|&(url, title)| PageRow {
                url: URLS[url],
                title: TITLES[title],
                favicon: None,
                visits: 0,
                last_visit: 0,
            }),
        )
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(512))]

        #[test]
        fn updating_one_page_key_at_a_time_matches_a_full_rebuild(
            marks in prop::collection::vec((0..URLS.len(), 0..TITLES.len()), 0..5),
            steps in prop::collection::vec(step(), 1..40),
            limit in 1usize..8,
        ) {
            let mut saved = Saved::new();
            let mut index = rebuilt_by_page_key(&saved, &marks, limit);
            for step in steps {
                let url = match step {
                    Step::Visit { url, title, visits, last_visit } => {
                        saved.insert(URLS[url], (TITLES[title], visits, last_visit));
                        URLS[url]
                    }
                    Step::Forget { url } => {
                        saved.remove(URLS[url]);
                        URLS[url]
                    }
                };
                let row = page_key_summary(&saved, url);
                let expected = rebuilt_by_page_key(&saved, &marks, limit);
                if !index.update_page(url, row, limit) {
                    index = rebuilt_by_page_key(&saved, &marks, limit);
                }
                prop_assert_eq!(&index, &expected);
            }
        }
    }

    #[test]
    fn anchor_split_visits_sum_for_segment_completion() {
        let rows = [
            PageRow {
                url: "https://example.com/alpha",
                title: "Alpha",
                favicon: None,
                visits: 1,
                last_visit: 30,
            },
            PageRow {
                url: "https://example.com/alpine/team",
                title: "Alpine Team",
                favicon: None,
                visits: 3,
                last_visit: 20,
            },
            PageRow {
                url: "https://example.com/alpha#overview",
                title: "Alpha Overview",
                favicon: None,
                visits: 100,
                last_visit: 10,
            },
        ];
        let full = SuggestionIndex::build(rows, []);
        let incremental = IncrementalIndex::build(rows, []);
        let engines = crate::engines::built_in_engines();
        let options = super::super::SuggestOptions::new(&engines[0], 40);
        let full_result = super::super::build_suggestions("example.com/al", &full, &[], &options);
        let inc_result =
            super::super::build_suggestions("example.com/al", &incremental.ranking, &[], &options);
        assert_eq!(full_result.completion, "pha");
        assert_eq!(inc_result, full_result);
    }

    #[test]
    fn update_page_rejects_mismatched_page_key_without_mutating_index() {
        let mut index = IncrementalIndex::build(
            [PageRow {
                url: "https://example.com/alpha#overview",
                title: "Alpha",
                favicon: None,
                visits: 5,
                last_visit: 10,
            }],
            [],
        );
        let before = index.clone();
        let mismatched = PageRow {
            url: "https://example.com/beta",
            title: "Beta",
            favicon: None,
            visits: 1,
            last_visit: 20,
        };
        assert!(!index.update_page("https://example.com/alpha", Some(mismatched), 10));
        assert_eq!(index, before);
    }

    #[test]
    fn build_deduplicates_exact_urls_keeps_spa_routes_distinct_and_updates_filter_bounds() {
        let mut rows: Vec<PageRow<'_>> = Vec::new();
        let distractors: Vec<String> = (0..70)
            .map(|n| format!("https://example.com/alp{n:02}"))
            .collect();
        for url in &distractors {
            rows.push(PageRow {
                url,
                title: "Distractor",
                favicon: None,
                visits: 20,
                last_visit: 50,
            });
        }
        rows.extend([
            PageRow {
                url: "https://example.com/target",
                title: "Target",
                favicon: None,
                visits: 2,
                last_visit: 1,
            },
            PageRow {
                url: "https://example.com/target",
                title: "Target Duplicate",
                favicon: None,
                visits: 2,
                last_visit: 2,
            },
            PageRow {
                url: "https://example.com/target#section",
                title: "Target Section",
                favicon: None,
                visits: 500,
                last_visit: 1,
            },
            PageRow {
                url: "https://example.com/target#!/bang",
                title: "Target Bang",
                favicon: None,
                visits: 1,
                last_visit: 1,
            },
            PageRow {
                url: "https://example.com/target#/route",
                title: "Target Route",
                favicon: None,
                visits: 1,
                last_visit: 1,
            },
        ]);
        let full = SuggestionIndex::build(rows.clone(), []);
        let incremental = IncrementalIndex::build(rows, []);
        assert_eq!(full.pages.len(), distractors.len() + 3);
        let target_at = *full.by_key.get("https://example.com/target").unwrap();
        assert_eq!(full.pages[target_at].visits, 502);
        let route_at = *full
            .by_key
            .get("https://example.com/target#/route")
            .unwrap();
        assert_eq!(full.pages[route_at].visits, 1);
        let bang_at = *full
            .by_key
            .get("https://example.com/target#!/bang")
            .unwrap();
        assert_eq!(full.pages[bang_at].visits, 1);
        let mut unpruned = full.clone();
        unpruned.filters = full.filters.unpruned();
        let engines = crate::engines::built_in_engines();
        let options = super::super::SuggestOptions::new(&engines[0], 60);
        for query in ["target", "example.com/t"] {
            let pruned = super::super::build_suggestions(query, &full, &[], &options);
            let exact = super::super::build_suggestions(query, &unpruned, &[], &options);
            let inc = super::super::build_suggestions(query, &incremental.ranking, &[], &options);
            assert_eq!(pruned, exact, "{query}");
            assert_eq!(inc, exact, "{query}");
        }
        assert_eq!(
            super::super::build_suggestions("example.com/t", &full, &[], &options).completion,
            "arget"
        );
    }
}
