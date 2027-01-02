use std::collections::{BTreeMap, HashSet};

use serde_json::value::{RawValue, to_raw_value};

use super::SettingError;
use crate::adaptive_dark::{MAX_SITES, normalize_site};

pub(super) const LONGEST_IMPORT: usize = 4 * 1024 * 1024;

type TextKey = fn(&str) -> Option<String>;

#[derive(Clone, Copy, Debug)]
pub(super) enum EntryList {
    Texts { most: usize, key: TextKey },
    Sites,
}

#[derive(Clone, Debug)]
pub(super) enum KeptEntries {
    Texts(Vec<Box<RawValue>>, TextKey),
    Sites(BTreeMap<String, Box<RawValue>>),
}

fn reads_site(site: &str, choice: &RawValue) -> bool {
    normalize_site(site).as_deref() == Some(site)
        && serde_json::from_str::<bool>(choice.get()).is_ok()
}

fn key_of(entry: &RawValue, key: TextKey) -> Option<String> {
    key(&serde_json::from_str::<String>(entry.get()).ok()?)
}

fn split<E, C: Default + Extend<E>>(
    entries: impl IntoIterator<Item = E>,
    most: usize,
    reads: impl Fn(&E) -> bool,
) -> (C, C) {
    let mut readable = 0;
    entries.into_iter().partition(|entry| {
        let shown = readable < most && reads(entry);
        readable += usize::from(shown);
        shown
    })
}

impl EntryList {
    pub(super) fn read(self, raw: &str) -> Option<(String, KeptEntries)> {
        let (readable, kept) = match self {
            Self::Texts { most, key } => {
                let entries: Vec<Box<RawValue>> = serde_json::from_str(raw).ok()?;
                let (readable, kept) =
                    split::<_, Vec<_>>(entries, most, |entry| key_of(entry, key).is_some());
                (
                    serde_json::to_string(&readable),
                    KeptEntries::Texts(kept, key),
                )
            }
            Self::Sites => {
                let entries: BTreeMap<String, Box<RawValue>> = serde_json::from_str(raw).ok()?;
                let (readable, kept) =
                    split::<_, BTreeMap<_, _>>(entries, MAX_SITES, |(site, choice)| {
                        reads_site(site, choice)
                    });
                (serde_json::to_string(&readable), KeptEntries::Sites(kept))
            }
        };
        Some((readable.ok()?, kept))
    }

    pub(super) fn load(self, raw: &str) -> Option<(String, KeptEntries)> {
        let (shown, mut kept) = self.read(raw)?;
        if let KeptEntries::Texts(kept, key) = &mut kept
            && !kept.is_empty()
        {
            drop_repeated(kept, &shown, *key).ok()?;
        }
        Some((shown, kept))
    }

    pub(super) fn keep_whole(self, raw: &str) -> KeptEntries {
        match self {
            Self::Texts { key, .. } => {
                KeptEntries::Texts(to_raw_value(&[raw]).into_iter().collect(), key)
            }
            Self::Sites => KeptEntries::Sites(BTreeMap::from([(
                raw.to_owned(),
                RawValue::NULL.to_owned(),
            )])),
        }
    }
}

impl KeptEntries {
    pub(super) fn is_empty(&self) -> bool {
        match self {
            Self::Texts(kept, _) => kept.is_empty(),
            Self::Sites(kept) => kept.is_empty(),
        }
    }

    pub(super) fn join_to(&mut self, saved: &str) -> Result<String, SettingError> {
        if self.is_empty() {
            return Ok(saved.to_owned());
        }
        match self {
            Self::Texts(kept, key) => join_texts(kept, saved, *key),
            Self::Sites(kept) => join_sites(kept, saved),
        }
        .map_err(|_| SettingError::InvalidValue)
    }
}

fn drop_repeated(
    kept: &mut Vec<Box<RawValue>>,
    shown: &str,
    key: TextKey,
) -> serde_json::Result<()> {
    let shown: Vec<String> = serde_json::from_str(shown)?;
    let shown: HashSet<String> = shown.iter().filter_map(|text| key(text)).collect();
    kept.retain(|entry| key_of(entry, key).is_none_or(|key| !shown.contains(&key)));
    Ok(())
}

fn join_texts(
    kept: &mut Vec<Box<RawValue>>,
    saved: &str,
    key: TextKey,
) -> serde_json::Result<String> {
    drop_repeated(kept, saved, key)?;
    let mut entries: Vec<&RawValue> = serde_json::from_str(saved)?;
    entries.extend(kept.iter().map(AsRef::as_ref));
    serde_json::to_string(&entries)
}

fn join_sites(
    kept: &mut BTreeMap<String, Box<RawValue>>,
    saved: &str,
) -> serde_json::Result<String> {
    let mut entries: BTreeMap<String, Box<RawValue>> = serde_json::from_str(saved)?;
    kept.retain(|site, _| !entries.contains_key(site));
    entries.extend(kept.clone());
    serde_json::to_string(&entries)
}
