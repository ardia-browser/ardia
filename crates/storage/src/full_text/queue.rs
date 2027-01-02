use std::collections::{HashSet, VecDeque};

use browsing::history_index::{
    PageText, canonical_url, host_matches_domain, normalize_site, url_host,
};

use super::IndexDocument;

pub const DEFAULT_QUEUE_CAPACITY: usize = 512;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OwnedIndexDocument {
    pub profile: String,
    pub url: String,
    pub source: Option<String>,
    pub title: String,
    pub text: PageText,
    pub visited_ms: i64,
    pub keep_earlier: bool,
}

impl OwnedIndexDocument {
    #[must_use]
    pub fn borrowed(&self) -> IndexDocument<'_> {
        IndexDocument {
            profile: &self.profile,
            url: &self.url,
            source: self.source.as_deref(),
            title: &self.title,
            text: &self.text,
            visited_ms: self.visited_ms,
            keep_earlier: self.keep_earlier,
        }
    }

    fn pages(&self) -> impl Iterator<Item = &str> {
        [Some(self.url.as_str()), self.source.as_deref()]
            .into_iter()
            .flatten()
    }

    #[must_use]
    pub fn replaces(&self, waiting: &Self) -> bool {
        !self.keep_earlier
            && self.source.is_some() == waiting.source.is_some()
            && self.profile == waiting.profile
            && canonical_url(&self.url) == canonical_url(&waiting.url)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Purge {
    Everything,
    Site {
        profile: Option<String>,
        domain: String,
    },
    Urls {
        profile: String,
        urls: Vec<String>,
        since_ms: i64,
    },
    Range {
        profile: Option<String>,
        since_ms: Option<i64>,
        until_ms: i64,
    },
    Profile(String),
}

impl Purge {
    pub fn covering(&self) -> impl Fn(&OwnedIndexDocument) -> bool + '_ {
        let urls: HashSet<&str> = match self {
            Self::Urls { urls, .. } => urls.iter().map(|url| canonical_url(url)).collect(),
            _ => HashSet::new(),
        };
        let site = match self {
            Self::Site { domain, .. } => normalize_site(domain),
            _ => None,
        };
        move |doc| match self {
            Self::Everything => true,
            Self::Profile(profile) => doc.profile == *profile,
            Self::Urls {
                profile, since_ms, ..
            } => {
                doc.profile == *profile
                    && doc.visited_ms >= *since_ms
                    && doc.pages().any(|url| urls.contains(canonical_url(url)))
            }
            Self::Range {
                profile,
                since_ms,
                until_ms,
            } => {
                profile.as_ref().is_none_or(|owner| *owner == doc.profile)
                    && since_ms.is_none_or(|since| (since..=*until_ms).contains(&doc.visited_ms))
            }
            Self::Site { profile, .. } => {
                profile.as_ref().is_none_or(|owner| *owner == doc.profile)
                    && site.as_ref().is_some_and(|site| {
                        doc.pages()
                            .filter_map(url_host)
                            .any(|host| host_matches_domain(&host, site))
                    })
            }
        }
    }
}

pub struct BoundedQueue<T> {
    items: VecDeque<T>,
    capacity: usize,
    dropped: u64,
}

impl<T> BoundedQueue<T> {
    pub fn new(capacity: usize) -> Self {
        let cap = capacity.max(1);
        Self {
            items: VecDeque::with_capacity(cap),
            capacity: cap,
            dropped: 0,
        }
    }

    pub fn try_push(&mut self, item: T) -> bool {
        if self.items.len() >= self.capacity {
            self.dropped = self.dropped.saturating_add(1);
            return false;
        }
        self.items.push_back(item);
        true
    }

    pub fn pop(&mut self) -> Option<T> {
        self.items.pop_front()
    }

    pub(super) fn front(&self) -> Option<&T> {
        self.items.front()
    }

    pub(super) fn iter(&self) -> impl Iterator<Item = &T> {
        self.items.iter()
    }

    pub(super) fn retain(&mut self, keep: impl FnMut(&T) -> bool) {
        self.items.retain(keep);
    }

    pub fn clear(&mut self) {
        self.items.clear();
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn capacity(&self) -> usize {
        self.capacity
    }

    pub fn dropped(&self) -> u64 {
        self.dropped
    }
}
