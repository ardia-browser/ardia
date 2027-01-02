use std::collections::{BTreeMap, HashSet};

use serde_json::value::{RawValue, to_raw_value};

use super::SettingError;
use crate::adaptive_dark::{MAX_SITES, normalize_site};

pub(super) const LONGEST_IMPORT: usize = 4 * 1024 * 1024;

#[derive(Clone, Copy, Debug)]
pub(super) enum EntryList {
    Texts {
        most: usize,
        reads: fn(&str) -> bool,
    },
    Sites,
}

#[derive(Clone, Debug)]
pub(super) enum KeptEntries {
    Texts(Vec<Box<RawValue>>),
    Sites(BTreeMap<String, Box<RawValue>>),
}

fn reads_site(site: &str, choice: &RawValue) -> bool {
    normalize_site(site).as_deref() == Some(site)
        && serde_json::from_str::<bool>(choice.get()).is_ok()
}

fn split_texts(
    entries: Vec<Box<RawValue>>,
    most: usize,
    reads: fn(&str) -> bool,
) -> (Vec<Box<RawValue>>, Vec<Box<RawValue>>) {
    let mut readable = Vec::new();
    let mut kept = Vec::new();
    let mut seen = HashSet::new();
    for entry in entries {
        match serde_json::from_str::<String>(entry.get()) {
            Ok(text) if reads(&text) => {
                if !seen.insert(text) {
                    continue;
                }
                if readable.len() < most {
                    readable.push(entry);
                } else {
                    kept.push(entry);
                }
            }
            _ => kept.push(entry),
        }
    }
    (readable, kept)
}

fn split_sites(
    entries: BTreeMap<String, Box<RawValue>>,
) -> (
    BTreeMap<String, Box<RawValue>>,
    BTreeMap<String, Box<RawValue>>,
) {
    let mut readable = 0;
    entries.into_iter().partition(|(site, choice)| {
        let shown = readable < MAX_SITES && reads_site(site, choice);
        readable += usize::from(shown);
        shown
    })
}

impl EntryList {
    pub(super) fn accepts(self, raw: &str) -> bool {
        match self {
            Self::Texts { most, reads } => serde_json::from_str::<Vec<String>>(raw)
                .is_ok_and(|entries| entries.len() <= most && entries.iter().all(|t| reads(t))),
            Self::Sites => {
                serde_json::from_str::<BTreeMap<String, Box<RawValue>>>(raw).is_ok_and(|entries| {
                    entries.len() <= MAX_SITES
                        && entries
                            .iter()
                            .all(|(site, choice)| reads_site(site, choice))
                })
            }
        }
    }

    pub(super) fn read(self, raw: &str) -> Option<(String, KeptEntries)> {
        let (readable, kept) = match self {
            Self::Texts { most, reads } => {
                let entries: Vec<Box<RawValue>> = serde_json::from_str(raw).ok()?;
                let (readable, kept) = split_texts(entries, most, reads);
                (serde_json::to_string(&readable), KeptEntries::Texts(kept))
            }
            Self::Sites => {
                let entries: BTreeMap<String, Box<RawValue>> = serde_json::from_str(raw).ok()?;
                let (readable, kept) = split_sites(entries);
                (serde_json::to_string(&readable), KeptEntries::Sites(kept))
            }
        };
        Some((readable.ok()?, kept))
    }

    pub(super) fn keep_whole(self, raw: &str) -> KeptEntries {
        match self {
            Self::Texts { .. } => KeptEntries::Texts(to_raw_value(&[raw]).into_iter().collect()),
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
            Self::Texts(kept) => kept.is_empty(),
            Self::Sites(kept) => kept.is_empty(),
        }
    }

    pub(super) fn join_to(&mut self, saved: &str) -> Result<String, SettingError> {
        if self.is_empty() {
            return Ok(saved.to_owned());
        }
        match self {
            Self::Texts(kept) => join_texts(kept, saved),
            Self::Sites(kept) => join_sites(kept, saved),
        }
        .map_err(|_| SettingError::InvalidValue)
    }
}

fn join_texts(kept: &mut Vec<Box<RawValue>>, saved: &str) -> serde_json::Result<String> {
    let chosen: HashSet<String> = serde_json::from_str(saved)?;
    kept.retain(|entry| {
        serde_json::from_str::<String>(entry.get()).map_or(true, |text| !chosen.contains(&text))
    });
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
