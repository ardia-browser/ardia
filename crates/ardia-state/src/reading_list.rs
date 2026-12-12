use crate::json;
use crate::model::Millis;
use indexmap::IndexMap;
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;

pub const MAX_READING_LIST_ITEMS: usize = 2_000;
pub const MAX_TITLE_CHARS: usize = 1_024;
pub const MAX_URL_CHARS: usize = 2_048;

pub fn is_web_url(url: &str) -> bool {
    let trimmed = url.trim();
    if trimmed.is_empty()
        || trimmed.chars().count() > MAX_URL_CHARS
        || trimmed.chars().any(char::is_control)
    {
        return false;
    }
    let lower = trimmed.as_bytes();
    let rest = if lower.len() > 8 && lower[..8].eq_ignore_ascii_case(b"https://") {
        &trimmed[8..]
    } else if lower.len() > 7 && lower[..7].eq_ignore_ascii_case(b"http://") {
        &trimmed[7..]
    } else {
        return false;
    };
    !rest.is_empty() && !rest.starts_with('/') && !rest.starts_with('?') && !rest.starts_with('#')
}

pub fn clamp_chars(text: &str, max: usize) -> String {
    text.chars().take(max).collect()
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadingListItem {
    pub url: String,
    #[serde(default, deserialize_with = "json::lenient")]
    pub title: String,
    #[serde(default, deserialize_with = "json::millis")]
    pub added_at: Millis,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "json::option_millis"
    )]
    pub read_at: Option<Millis>,
}

impl ReadingListItem {
    pub fn sanitized(
        url: &str,
        title: &str,
        added_at: Millis,
        read_at: Option<Millis>,
    ) -> Option<Self> {
        let trimmed_url = url.trim();
        if !is_web_url(trimmed_url) {
            return None;
        }
        let url = trimmed_url.to_owned();
        let raw_title = title.trim();
        let title = if raw_title.is_empty() {
            clamp_chars(&url, MAX_TITLE_CHARS)
        } else {
            clamp_chars(raw_title, MAX_TITLE_CHARS)
        };
        Some(ReadingListItem {
            url,
            title,
            added_at: added_at.max(0),
            read_at: read_at.map(|v| v.max(0)),
        })
    }
}

pub fn compare_items(a: &ReadingListItem, b: &ReadingListItem) -> Ordering {
    b.added_at.cmp(&a.added_at).then_with(|| a.url.cmp(&b.url))
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ReadingList {
    items: IndexMap<String, ReadingListItem>,
}

impl ReadingList {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn from_items(entries: impl IntoIterator<Item = ReadingListItem>) -> Self {
        let mut by_url: IndexMap<String, ReadingListItem> = IndexMap::new();
        for entry in entries {
            if let Some(clean) =
                ReadingListItem::sanitized(&entry.url, &entry.title, entry.added_at, entry.read_at)
            {
                by_url.insert(clean.url.clone(), clean);
            }
        }
        let mut list = ReadingList { items: by_url };
        list.trim_to_cap();
        list
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn contains(&self, url: &str) -> bool {
        self.items.contains_key(url.trim())
    }

    pub fn get(&self, url: &str) -> Option<&ReadingListItem> {
        self.items.get(url.trim())
    }

    pub fn items(&self) -> impl Iterator<Item = &ReadingListItem> {
        self.items.values()
    }

    pub fn sorted(&self) -> Vec<ReadingListItem> {
        let mut out: Vec<ReadingListItem> = self.items.values().cloned().collect();
        out.sort_by(compare_items);
        out
    }

    pub fn save(
        &mut self,
        url: &str,
        title: &str,
        added_at: Millis,
        read_at: Option<Millis>,
    ) -> bool {
        let Some(item) = ReadingListItem::sanitized(url, title, added_at, read_at) else {
            return false;
        };
        if let Some(existing) = self.items.get(&item.url) {
            if existing == &item {
                return false;
            }
            self.items.insert(item.url.clone(), item);
            return true;
        }
        if self.items.len() >= MAX_READING_LIST_ITEMS
            && let Some(oldest) = self.items.values().max_by(|a, b| compare_items(a, b))
            && compare_items(&item, oldest) != Ordering::Less
        {
            return false;
        }
        self.items.insert(item.url.clone(), item);
        self.trim_to_cap();
        true
    }

    pub fn remove(&mut self, url: &str) -> bool {
        self.items.shift_remove(url.trim()).is_some()
    }

    pub fn set_read(&mut self, url: &str, read_at: Option<Millis>) -> bool {
        let Some(item) = self.items.get_mut(url.trim()) else {
            return false;
        };
        let next = read_at.map(|v| v.max(0));
        if item.read_at == next {
            return false;
        }
        item.read_at = next;
        true
    }

    fn trim_to_cap(&mut self) {
        if self.items.len() <= MAX_READING_LIST_ITEMS {
            return;
        }
        let mut sorted: Vec<ReadingListItem> = self.items.values().cloned().collect();
        sorted.sort_by(compare_items);
        sorted.truncate(MAX_READING_LIST_ITEMS);
        self.items = sorted
            .into_iter()
            .map(|item| (item.url.clone(), item))
            .collect();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_web_urls_and_rejects_non_web_schemes() {
        assert!(is_web_url("https://example.com/article"));
        assert!(is_web_url("HTTP://example.com/post"));
        assert!(!is_web_url(""));
        assert!(!is_web_url("ardia://reading-list"));
        assert!(!is_web_url("javascript:alert(1)"));
        assert!(!is_web_url("file:///etc/hosts"));
        assert!(!is_web_url("https://"));
        assert!(!is_web_url(&format!(
            "https://example.com/{}",
            "a".repeat(MAX_URL_CHARS)
        )));
    }

    #[test]
    fn saves_sorts_toggles_read_removes_and_caps() {
        let mut list = ReadingList::new();
        assert!(!list.save("about:blank", "Blank", 10, None));
        assert!(list.save("https://a.example/old", "Old", 100, None));
        assert!(list.save("https://b.example/new", "New", 200, None));
        assert!(!list.save("https://b.example/new", "New", 200, None));

        assert_eq!(
            list.sorted()
                .iter()
                .map(|i| i.url.as_str())
                .collect::<Vec<_>>(),
            vec!["https://b.example/new", "https://a.example/old"]
        );
        assert!(list.set_read("https://a.example/old", Some(300)));
        assert_eq!(
            list.get("https://a.example/old").unwrap().read_at,
            Some(300)
        );
        assert!(list.set_read("https://a.example/old", None));
        assert_eq!(list.get("https://a.example/old").unwrap().read_at, None);
        assert!(list.remove("https://a.example/old"));
        assert!(!list.contains("https://a.example/old"));
    }

    #[test]
    fn trims_oldest_entries_above_cap() {
        let items = (0..(MAX_READING_LIST_ITEMS + 5)).map(|i| ReadingListItem {
            url: format!("https://cap.example/{i}"),
            title: format!("Item {i}"),
            added_at: i as Millis,
            read_at: None,
        });
        let mut list = ReadingList::from_items(items);
        assert_eq!(list.len(), MAX_READING_LIST_ITEMS);
        assert!(!list.save("https://cap.example/older", "Older", 0, None));
        let sorted = list.sorted();
        assert_eq!(
            sorted[0].url,
            format!("https://cap.example/{}", MAX_READING_LIST_ITEMS + 4)
        );
        assert_eq!(
            sorted[MAX_READING_LIST_ITEMS - 1].url,
            "https://cap.example/5"
        );
    }
}
