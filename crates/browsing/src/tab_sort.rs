use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::hash::Hash;

use omnibox::url::{display_host, host_of};

use crate::tab_groups::{TabGroup, site_label_key};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TabSortKey {
    Site,
    Title,
}

impl TabSortKey {
    pub const ALL: [TabSortKey; 2] = [TabSortKey::Site, TabSortKey::Title];

    #[must_use]
    pub fn arg(self) -> &'static str {
        match self {
            TabSortKey::Site => "site",
            TabSortKey::Title => "title",
        }
    }

    #[must_use]
    pub fn from_arg(arg: &str) -> Option<TabSortKey> {
        TabSortKey::ALL.into_iter().find(|key| key.arg() == arg)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SortLabel {
    pub site: String,
    pub title: String,
}

fn collate(a: &str, b: &str) -> Ordering {
    a.to_lowercase().cmp(&b.to_lowercase())
}

#[must_use]
pub fn sorted_slots(entries: &[Option<SortLabel>], key: TabSortKey) -> Vec<usize> {
    let mut loose: Vec<(usize, &SortLabel)> = entries
        .iter()
        .enumerate()
        .filter_map(|(at, label)| label.as_ref().map(|label| (at, label)))
        .collect();
    loose.sort_by(|(a_at, a), (z_at, z)| {
        let by_site = match key {
            TabSortKey::Site => a
                .site
                .is_empty()
                .cmp(&z.site.is_empty())
                .then_with(|| collate(&a.site, &z.site)),
            TabSortKey::Title => Ordering::Equal,
        };
        by_site
            .then_with(|| collate(&a.title, &z.title))
            .then_with(|| a_at.cmp(z_at))
    });
    let mut next = loose.into_iter().map(|(at, _)| at);
    entries
        .iter()
        .enumerate()
        .map(|(at, label)| match label {
            Some(_) => next.next().unwrap_or(at),
            None => at,
        })
        .collect()
}

#[must_use]
pub fn undo_slots<T: Eq + Hash>(now: &[T], before: &[T], after: &[T]) -> Option<Vec<usize>> {
    let live: HashMap<&T, usize> = now.iter().enumerate().map(|(at, e)| (e, at)).collect();
    let was: HashSet<&T> = before.iter().collect();
    let kept: Vec<&T> = now.iter().filter(|e| was.contains(e)).collect();
    let back: Vec<&T> = before.iter().filter(|e| live.contains_key(e)).collect();
    let sorted_now: Vec<&T> = after.iter().filter(|e| live.contains_key(e)).collect();
    if kept != sorted_now || kept == back {
        return None;
    }
    let mut next = back.into_iter();
    Some(
        now.iter()
            .enumerate()
            .map(|(at, entry)| {
                if was.contains(entry) {
                    next.next().and_then(|e| live.get(e)).copied().unwrap_or(at)
                } else {
                    at
                }
            })
            .collect(),
    )
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SortTab<'a> {
    pub id: &'a str,
    pub url: &'a str,
    pub title: &'a str,
    pub space: &'a str,
    pub position: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TabSort {
    pub shown: Vec<String>,
    pub order: Vec<String>,
    pub was: Vec<String>,
    pub stored: Vec<String>,
    pub homes: Vec<String>,
    pub tabs: u32,
}

fn groups_by_tab(groups: &[TabGroup]) -> HashMap<&str, &str> {
    let mut group_of = HashMap::new();
    for group in groups {
        for id in &group.tab_ids {
            group_of.entry(id.as_str()).or_insert(group.id.as_str());
        }
    }
    group_of
}

fn home_of(tab: &SortTab<'_>, group_of: &HashMap<&str, &str>) -> String {
    format!("{}/{}", tab.space, group_of.get(tab.id).unwrap_or(&""))
}

fn label_of(tab: &SortTab<'_>) -> SortLabel {
    let title = tab.title.trim();
    SortLabel {
        site: site_label_key(tab.url),
        title: if title.is_empty() {
            display_host(&host_of(tab.url))
        } else {
            title.to_owned()
        },
    }
}

fn arranged<'a>(
    tabs: &[SortTab<'a>],
    group_of: &HashMap<&str, &str>,
    key: TabSortKey,
) -> Option<Vec<&'a str>> {
    let mut labels: Vec<Option<SortLabel>> = Vec::new();
    let mut entries: Vec<Vec<&'a str>> = Vec::new();
    let mut placed: HashMap<&str, usize> = HashMap::new();
    for tab in tabs {
        let group = group_of.get(tab.id);
        if let Some(entry) = group
            .and_then(|group| placed.get(group))
            .and_then(|at| entries.get_mut(*at))
        {
            entry.push(tab.id);
            continue;
        }
        if let Some(group) = group {
            placed.insert(*group, entries.len());
        }
        labels.push(group.is_none().then(|| label_of(tab)));
        entries.push(vec![tab.id]);
    }
    let slots = sorted_slots(&labels, key);
    if slots.iter().enumerate().all(|(at, from)| at == *from) {
        return None;
    }
    let sorted = slots.iter().filter_map(|at| entries.get(*at));
    Some(sorted.flatten().copied().collect())
}

#[must_use]
pub fn plan_sort(shown: &[SortTab<'_>], groups: &[TabGroup], key: TabSortKey) -> Option<TabSort> {
    let group_of = groups_by_tab(groups);
    let mut stored = shown.to_vec();
    stored.sort_by_key(|tab| tab.position);
    let sorted = [shown, &stored].map(|tabs| arranged(tabs, &group_of, key));
    if sorted.iter().all(Option::is_none) {
        return None;
    }
    let homes = stored.iter().map(|tab| home_of(tab, &group_of)).collect();
    let ids = |tabs: &[SortTab<'_>]| tabs.iter().map(|tab| tab.id.to_owned()).collect();
    let [shown, was]: [Vec<String>; 2] = [ids(shown), ids(&stored)];
    let [order, stored] =
        sorted.map(|ids| ids.map(|ids| ids.into_iter().map(str::to_owned).collect::<Vec<_>>()));
    let loose = shown
        .iter()
        .filter(|id| !group_of.contains_key(id.as_str()));
    let tabs = u32::try_from(loose.count()).unwrap_or(u32::MAX);
    Some(TabSort {
        order: order.unwrap_or_else(|| shown.clone()),
        stored: stored.unwrap_or_else(|| was.clone()),
        shown,
        was,
        homes,
        tabs,
    })
}

#[must_use]
pub fn undo_order(
    sort: &TabSort,
    live: &[SortTab<'_>],
    groups: &[TabGroup],
) -> Option<Vec<String>> {
    let group_of = groups_by_tab(groups);
    let ids = sort.was.iter().map(String::as_str);
    let homes: HashMap<&str, &String> = ids.zip(&sort.homes).collect();
    let stayed = |tab: &SortTab<'_>| {
        let was = homes.get(tab.id);
        was.is_none_or(|was| **was == home_of(tab, &group_of))
    };
    if !live.iter().all(stayed) {
        return None;
    }
    let live: Vec<String> = live.iter().map(|tab| tab.id.to_owned()).collect();
    let slots = undo_slots(&live, &sort.was, &sort.stored)?;
    let ours: HashSet<&String> = sort.was.iter().collect();
    Some(
        slots
            .into_iter()
            .filter_map(|at| live.get(at))
            .filter(|id| ours.contains(id))
            .cloned()
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tab<'a>(id: &'a str, url: &'a str, title: &'a str, position: usize) -> SortTab<'a> {
        SortTab {
            id,
            url,
            title,
            space: "",
            position,
        }
    }

    #[test]
    fn every_short_list_keeps_fixed_slots_and_undoes_to_where_it_began() {
        let choices = [
            None,
            Some(("", "b")),
            Some(("a", "B")),
            Some(("a", "a")),
            Some(("b", "a")),
        ];
        let base = choices.len();
        for len in 0..=5u32 {
            for case in 0..base.pow(len) {
                let entries: Vec<Option<SortLabel>> = (0..len)
                    .map(|at| {
                        choices[case / base.pow(at) % base].map(|(site, title)| SortLabel {
                            site: site.to_owned(),
                            title: title.to_owned(),
                        })
                    })
                    .collect();
                for key in TabSortKey::ALL {
                    let slots = sorted_slots(&entries, key);
                    let mut all = slots.clone();
                    all.sort_unstable();
                    let now: Vec<usize> = (0..entries.len()).collect();
                    assert_eq!(all, now);
                    for (at, from) in slots.iter().enumerate() {
                        assert!(entries[at].is_some() || at == *from);
                    }
                    let sorted: Vec<Option<SortLabel>> =
                        slots.iter().map(|at| entries[*at].clone()).collect();
                    assert_eq!(sorted_slots(&sorted, key), now);
                    let undone = undo_slots(&slots, &now, &slots)
                        .map(|back| back.iter().map(|at| slots[*at]).collect::<Vec<_>>());
                    assert_eq!(undone, (slots != now).then_some(now));
                }
            }
        }
    }

    #[test]
    fn a_plan_keeps_groups_whole_and_remembers_the_stored_order() {
        let shown = [
            tab("d", "https://d.test/", "Delta", 5),
            tab("g1", "https://z.test/", "Zed", 1),
            tab("c", "https://c.test/", "", 2),
            tab("g2", "https://y.test/", "Yes", 3),
            tab("a", "https://www.a.test/", "alpha", 4),
        ];
        let groups = [TabGroup {
            id: "g".to_owned(),
            name: "G".to_owned(),
            collapsed: false,
            is_private: false,
            tab_ids: vec!["g1".to_owned(), "g2".to_owned()],
        }];
        let sort = plan_sort(&shown, &groups, TabSortKey::Title).expect("a plan");
        assert_eq!(sort.shown, ["d", "g1", "c", "g2", "a"]);
        assert_eq!(sort.order, ["a", "g1", "g2", "c", "d"]);
        assert_eq!(sort.was, ["g1", "c", "g2", "a", "d"]);
        assert_eq!(sort.stored, ["g1", "g2", "a", "c", "d"]);
        assert_eq!(sort.tabs, 3);
        let undo = |ids: &[&str], groups: &[TabGroup]| {
            let live: Vec<SortTab<'_>> = ids.iter().map(|id| tab(id, "", "", 0)).collect();
            undo_order(&sort, &live, groups)
        };
        let live = ["new", "g1", "g2", "a", "c", "d"];
        assert_eq!(undo(&live, &groups), Some(sort.was.clone()));
        assert_eq!(undo(&["new", "g1", "g2", "a", "d"], &groups), None);
        assert_eq!(undo(&["d", "a", "g1", "g2", "c"], &groups), None);
        let mut regrouped = groups.clone();
        regrouped[0].tab_ids.push("c".to_owned());
        assert_eq!(undo(&live, &regrouped), None);
        assert_eq!(undo(&live, &[]), None);
        let recent: Vec<SortTab<'_>> = shown.iter().rev().copied().collect();
        let stack = plan_sort(&recent, &groups, TabSortKey::Title).expect("a plan");
        assert_eq!(stack.order, stack.shown);
        assert_eq!(stack.stored, sort.stored);
        assert_eq!(plan_sort(&shown[1..2], &groups, TabSortKey::Site), None);
    }

    #[test]
    fn a_sorted_stack_still_sorts_when_the_stored_order_does_not_match() {
        let mut stack = [
            tab("a", "https://a.test/", "Alpha", 1),
            tab("b", "https://b.test/", "Bravo", 0),
        ];
        let sort = plan_sort(&stack, &[], TabSortKey::Title).expect("a plan");
        assert_eq!(sort.order, ["a", "b"]);
        assert_eq!(sort.stored, ["a", "b"]);
        assert_eq!(sort.was, ["b", "a"]);
        stack[1].position = 2;
        assert_eq!(plan_sort(&stack, &[], TabSortKey::Title), None);
    }
}
