use std::collections::{HashMap, HashSet};

use ardia_omnibox::suggest::{document_key, page_key};
use rusqlite::{Params, Transaction};

use crate::error::StoreResult;

type Space = Option<String>;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GonePages {
    everything: bool,
    everywhere: HashSet<String>,
    by_space: HashMap<Space, HashSet<String>>,
    visited_since: HashMap<Space, HashSet<String>>,
}

impl GonePages {
    pub(crate) fn everything() -> Self {
        Self {
            everything: true,
            ..Self::default()
        }
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    #[must_use]
    pub fn covers(&self, url: &str, space: Option<&str>) -> bool {
        self.covers_page(&page_key(url), space)
    }

    fn covers_page(&self, page: &str, space: Option<&str>) -> bool {
        let is_in = |spaces: &HashMap<Space, HashSet<String>>| {
            spaces
                .iter()
                .any(|(of, pages)| of.as_deref() == space && pages.contains(page))
        };
        let is_gone = self.everything || self.everywhere.contains(page) || is_in(&self.by_space);
        is_gone && !is_in(&self.visited_since)
    }

    pub(crate) fn visited(&mut self, url: &str, space: Option<&str>) {
        let page = page_key(url);
        if self.covers_page(&page, space) {
            let pages = self.visited_since.entry(space.map(str::to_owned));
            pages.or_default().insert(page);
        }
    }

    pub(crate) fn add(&mut self, more: Self) {
        if more.everything {
            *self = more;
            return;
        }
        for (space, pages) in &mut self.visited_since {
            pages.retain(|page| !more.covers_page(page, space.as_deref()));
        }
        if self.everything {
            return;
        }
        self.everywhere.extend(more.everywhere);
        for (space, pages) in more.by_space {
            self.by_space.entry(space).or_default().extend(pages);
        }
    }
}

#[derive(Default)]
pub(crate) struct Deleted {
    documents: HashMap<String, HashMap<String, HashSet<Space>>>,
}

impl Deleted {
    fn spaces_of(&mut self, url: &str) -> &mut HashSet<Space> {
        self.documents
            .entry(document_key(url).to_owned())
            .or_default()
            .entry(page_key(url))
            .or_default()
    }

    pub(crate) fn asked(&mut self, url: &str, spaces: impl IntoIterator<Item = Space>) {
        self.spaces_of(url).extend(spaces);
    }

    pub(crate) fn delete(
        &mut self,
        tx: &Transaction<'_>,
        filter: &str,
        values: impl Params,
    ) -> StoreResult<u64> {
        let mut statement = tx.prepare_cached(&format!(
            "DELETE FROM visits WHERE {filter} RETURNING url, space_id"
        ))?;
        let mut rows = statement.query(values)?;
        let mut removed = 0u64;
        while let Some(row) = rows.next()? {
            self.spaces_of(&row.get::<_, String>(0)?)
                .insert(row.get(1)?);
            removed = removed.saturating_add(1);
        }
        Ok(removed)
    }

    pub(crate) fn without_visits_left(self, tx: &Transaction<'_>) -> StoreResult<GonePages> {
        let mut gone = GonePages::default();
        let mut statement = tx.prepare(
            "SELECT DISTINCT url, space_id FROM visits WHERE url IN (?1, ?1 || '/') \
             OR (url >= ?1 || '#' AND url < ?1 || '$') \
             OR (url >= ?1 || '/#' AND url < ?1 || '/$')",
        )?;
        for (document, pages) in self.documents {
            let mut left: HashMap<String, HashSet<Space>> = HashMap::new();
            let mut rows = statement.query([document])?;
            while let Some(row) = rows.next()? {
                let page = page_key(&row.get::<_, String>(0)?);
                left.entry(page).or_default().insert(row.get(1)?);
            }
            for (page, spaces) in pages {
                let Some(left) = left.get(&page) else {
                    gone.everywhere.insert(page);
                    continue;
                };
                for space in spaces.difference(left) {
                    gone.by_space
                        .entry(space.clone())
                        .or_default()
                        .insert(page.clone());
                }
            }
        }
        Ok(gone)
    }
}

#[cfg(test)]
#[path = "gone_pages_tests.rs"]
mod tests;
