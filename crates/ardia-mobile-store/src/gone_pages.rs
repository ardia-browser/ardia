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
        if self.everything {
            return true;
        }
        let page = page_key(url);
        self.everywhere.contains(&page)
            || self
                .by_space
                .iter()
                .any(|(of, pages)| of.as_deref() == space && pages.contains(&page))
    }

    pub(crate) fn add(&mut self, more: Self) {
        if self.everything || more.everything {
            *self = Self::everything();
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
    pages: HashMap<String, (String, HashSet<Space>)>,
}

impl Deleted {
    pub(crate) fn note(&mut self, url: &str, space: Space) {
        self.pages
            .entry(page_key(url))
            .or_insert_with(|| (document_key(url).to_owned(), HashSet::new()))
            .1
            .insert(space);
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
            self.note(&row.get::<_, String>(0)?, row.get(1)?);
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
        for (page, (document, spaces)) in self.pages {
            let mut left: HashSet<Space> = HashSet::new();
            let mut rows = statement.query([document])?;
            while let Some(row) = rows.next()? {
                if page_key(&row.get::<_, String>(0)?) == page {
                    left.insert(row.get(1)?);
                }
            }
            if left.is_empty() {
                gone.everywhere.insert(page);
                continue;
            }
            for space in spaces.difference(&left) {
                gone.by_space
                    .entry(space.clone())
                    .or_default()
                    .insert(page.clone());
            }
        }
        Ok(gone)
    }
}

#[cfg(test)]
#[path = "gone_pages_tests.rs"]
mod tests;
