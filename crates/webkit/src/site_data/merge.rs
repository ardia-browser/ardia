use std::collections::{BTreeMap, HashSet};

use state::model::PageEngine;

use super::{
    Base, PageCookie, StorageItems, bare_domain, classify_drm_storage, cookie_expiry_minute,
    cookie_fingerprint, cookie_map, covered_by, domain_of_key, site_of_host, storage_fingerprint,
    storage_map,
};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SourceWins {
    pub one_side_missing: bool,
    pub both_present_within: Vec<String>,
}

impl SourceWins {
    #[cfg(any(test, feature = "test-hooks"))]
    pub fn when_one_side_missing(wins: bool) -> Self {
        Self {
            one_side_missing: wins,
            both_present_within: Vec::new(),
        }
    }

    fn decides(&self, source: Option<&PageCookie>, dest: Option<&PageCookie>) -> bool {
        match (source, dest) {
            (Some(source), Some(_)) => self.overrides(source),
            _ => self.one_side_missing,
        }
    }

    fn overrides(&self, source: &PageCookie) -> bool {
        covered_by(&source.domain, &self.both_present_within)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CarryCause {
    Sync,
    PageMove,
}

impl CarryCause {
    pub fn source_wins(
        self,
        newer: bool,
        to: PageEngine,
        open_in_dest: bool,
        site: &str,
    ) -> SourceWins {
        let moving_in = self == Self::PageMove && to == PageEngine::Webkit && !open_in_dest;
        SourceWins {
            one_side_missing: newer,
            both_present_within: if moving_in {
                vec![bare_domain(site)]
            } else {
                Vec::new()
            },
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SiteReach {
    OwnStorage,
    EveryContainer,
}

fn cookie_base_expired(fingerprint: &str, now_seconds: f64) -> bool {
    fingerprint
        .rsplit_once('|')
        .and_then(|(_, minute)| minute.parse::<i64>().ok())
        .is_some_and(|minute| minute as f64 * 60.0 <= now_seconds)
}

#[allow(clippy::too_many_arguments)]
pub fn merge_site_cookies(
    source: &[PageCookie],
    dest: &[PageCookie],
    base: &Base,
    webkit_expiries: &mut BTreeMap<String, i64>,
    now_seconds: f64,
    source_wins: SourceWins,
    to: PageEngine,
    webkit_drops_count: impl Fn(&str) -> bool,
) -> Merged<PageCookie> {
    let source = cookie_map(source, now_seconds);
    let dest = cookie_map(dest, now_seconds);
    let mut merged = merge_into(
        &source,
        &dest,
        base,
        cookie_fingerprint,
        |source, dest| {
            (to == PageEngine::Webkit || source.is_some()) && source_wins.decides(source, dest)
        },
        |source| source_wins.overrides(source),
        |key| {
            to == PageEngine::Webkit
                || (webkit_drops_count(key)
                    && !webkit_expiries
                        .get(key)
                        .is_some_and(|minute| *minute as f64 * 60.0 <= now_seconds)
                    && !base
                        .get(key)
                        .is_some_and(|fp| cookie_base_expired(fp, now_seconds)))
        },
        |key| to == PageEngine::Chromium || webkit_drops_count(key),
    );
    keep_split_logins_whole(&mut merged, &source, &dest, base, &source_wins);
    merged.divergent.retain(|key| {
        source
            .get(key)
            .zip(dest.get(key))
            .is_some_and(|(s, d)| s.value != d.value)
    });
    let (webkit, chromium) = if to == PageEngine::Chromium {
        (&source, &dest)
    } else {
        (&dest, &source)
    };
    for (key, cookie) in webkit {
        if let Some(other) = chromium.get(key)
            && cookie.value == other.value
            && cookie.expires < other.expires
            && let Some(minute) = cookie_expiry_minute(cookie)
        {
            webkit_expiries.insert(key.clone(), minute);
        } else {
            webkit_expiries.remove(key);
        }
    }
    if to == PageEngine::Chromium {
        merged.put.retain(|(key, source)| {
            let Some(dest) = dest.get(key) else {
                return true;
            };
            let replace = if source.value != dest.value {
                webkit_drops_count(key)
            } else {
                !source.session
                    && source.expires > 0.0
                    && (dest.session || source.expires > dest.expires)
            };
            if !replace {
                merged.base.insert(key.clone(), cookie_fingerprint(dest));
            }
            replace
        });
    }
    merged
}

fn keep_split_logins_whole(
    merged: &mut Merged<PageCookie>,
    source: &BTreeMap<String, PageCookie>,
    dest: &BTreeMap<String, PageCookie>,
    base: &Base,
    source_wins: &SourceWins,
) {
    let same_login = |a: &str, b: &str| {
        let (a, b) = (bare_domain(a), bare_domain(b));
        site_of_host(&a) == site_of_host(&b)
            || covered_by(&a, std::slice::from_ref(&b))
            || covered_by(&b, std::slice::from_ref(&a))
    };
    let moving: HashSet<&String> = merged
        .put
        .iter()
        .chain(&merged.drop)
        .map(|(key, _)| key)
        .collect();
    let split: HashSet<String> = dest
        .iter()
        .filter(|(key, kept)| {
            !moving.contains(key)
                && base.get(*key).is_some_and(|shared| {
                    let theirs = source.get(*key).map(cookie_fingerprint);
                    let ours = cookie_fingerprint(kept);
                    ours != *shared
                        && theirs.as_ref() != Some(shared)
                        && theirs.as_ref() != Some(&ours)
                })
        })
        .map(|(key, _)| domain_of_key(key).to_owned())
        .collect();
    if split.is_empty() {
        return;
    }
    let within = |domains: &HashSet<String>, key: &str| {
        domains
            .iter()
            .any(|domain| same_login(domain_of_key(key), domain))
    };
    let mut kept = Vec::new();
    merged.put.retain(|(key, cookie)| {
        let replaces = dest.get(key).is_some_and(|own| own.value != cookie.value);
        let stays = replaces && !source_wins.overrides(cookie) && within(&split, key);
        if stays {
            kept.push(key.clone());
        }
        !stays
    });
    let switched: HashSet<String> = kept
        .iter()
        .map(|key| domain_of_key(key).to_owned())
        .collect();
    merged.drop.retain(|(key, _)| {
        let stays = within(&switched, key);
        if stays {
            kept.push(key.clone());
        }
        !stays
    });
    for key in kept {
        merged.held += 1;
        if source.contains_key(&key) {
            merged.divergent.push(key.clone());
        }
        match base.get(&key) {
            Some(shared) => merged.base.insert(key, shared.clone()),
            None => merged.base.remove(&key),
        };
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Merged<T> {
    pub put: Vec<(String, T)>,
    pub drop: Vec<(String, T)>,
    pub divergent: Vec<String>,
    pub base: Base,
    pub conflicts: u64,
    pub held: u64,
    pub skipped_drm: u64,
}

#[allow(clippy::too_many_arguments)]
pub fn merge_into<T: Clone>(
    source: &BTreeMap<String, T>,
    dest: &BTreeMap<String, T>,
    base: &Base,
    fingerprint: impl Fn(&T) -> String,
    source_wins: impl Fn(Option<&T>, Option<&T>) -> bool,
    source_overrides: impl Fn(&T) -> bool,
    source_drops_count: impl Fn(&str) -> bool,
    dest_drops_count: impl Fn(&str) -> bool,
) -> Merged<T> {
    let mut merged = Merged {
        put: Vec::new(),
        drop: Vec::new(),
        divergent: Vec::new(),
        base: base.clone(),
        conflicts: 0,
        held: 0,
        skipped_drm: 0,
    };
    let mut keys: Vec<&String> = Vec::new();
    let mut seen: HashSet<&String> = HashSet::new();
    for key in source.keys().chain(dest.keys()).chain(base.keys()) {
        if seen.insert(key) {
            keys.push(key);
        }
    }
    for key in keys {
        let s = source.get(key);
        let d = dest.get(key);
        let sf = s.map(&fingerprint);
        let df = d.map(&fingerprint);
        let bf = base.get(key).cloned();
        if sf == df {
            match sf {
                None => {
                    merged.base.remove(key);
                }
                Some(f) => {
                    merged.base.insert(key.clone(), f);
                }
            }
            continue;
        }
        let restore_dest = s.is_some() && d.is_none() && bf.is_some() && !dest_drops_count(key);
        let overridden = matches!((s, d), (Some(s), Some(_)) if source_overrides(s));
        if !restore_dest && !overridden && sf == bf {
            if s.is_some() && d.is_some() {
                merged.divergent.push(key.clone());
            }
            continue;
        }
        if s.is_none() && !source_drops_count(key) {
            merged.held += 1;
            continue;
        }
        if restore_dest {
            merged.held += 1;
        } else if df != bf && sf != bf {
            merged.conflicts += 1;
            if !source_wins(s, d) {
                if s.is_some() && d.is_some() {
                    merged.divergent.push(key.clone());
                }
                continue;
            }
        }
        if let Some(s) = s {
            merged.put.push((key.clone(), s.clone()));
        } else if let Some(d) = d {
            merged.drop.push((key.clone(), d.clone()));
        }
        match sf {
            None => {
                merged.base.remove(key);
            }
            Some(f) => {
                merged.base.insert(key.clone(), f);
            }
        }
    }
    merged
}

pub fn merge_site_storage(
    source: &StorageItems,
    dest: &StorageItems,
    base: &Base,
    wins: bool,
    to: PageEngine,
    webkit_can_drop: bool,
) -> Merged<String> {
    let mut source_map = storage_map(source);
    let mut dest_map = storage_map(dest);
    let mut drm_keys = HashSet::new();
    let mut skipped_drm = 0u64;
    for (k, v) in &source_map {
        if classify_drm_storage(k, v).is_engine_specific() {
            drm_keys.insert(k.clone());
            skipped_drm += 1;
        }
    }
    for (k, v) in &dest_map {
        if classify_drm_storage(k, v).is_engine_specific() {
            drm_keys.insert(k.clone());
        }
    }
    let mut filtered_base = base.clone();
    for key in &drm_keys {
        source_map.remove(key);
        dest_map.remove(key);
        filtered_base.remove(key);
    }
    let mut merged = merge_into(
        &source_map,
        &dest_map,
        &filtered_base,
        |value| storage_fingerprint(value),
        |_, _| wins,
        |_| false,
        |_| to == PageEngine::Webkit || webkit_can_drop,
        |_| to == PageEngine::Chromium || webkit_can_drop,
    );
    merged.skipped_drm = skipped_drm;
    merged
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOGIN: [&str; 3] = ["SID", "LSID", "__Secure-1PSIDTS"];

    fn login(session: &str, rotated: usize) -> Vec<PageCookie> {
        LOGIN
            .iter()
            .enumerate()
            .map(|(at, name)| PageCookie {
                name: (*name).to_owned(),
                value: format!("{session}:{}", (rotated >> at) & 1),
                domain: if *name == "LSID" {
                    "accounts.google.com"
                } else {
                    ".google.com"
                }
                .to_owned(),
                path: "/".to_owned(),
                expires: 2_000_000_000.0,
                secure: true,
                ..PageCookie::default()
            })
            .collect()
    }

    fn after(dest: &[PageCookie], merged: &Merged<PageCookie>) -> Vec<String> {
        let mut jar = cookie_map(dest, 1.0);
        for (key, cookie) in &merged.put {
            jar.insert(key.clone(), cookie.clone());
        }
        for (key, _) in &merged.drop {
            jar.remove(key);
        }
        jar.values().map(|cookie| cookie.value.clone()).collect()
    }

    #[test]
    fn a_split_login_never_mixes_with_another_and_still_signs_out() {
        let base = cookie_map(&login("first", 0), 1.0)
            .iter()
            .map(|(key, cookie)| (key.clone(), cookie_fingerprint(cookie)))
            .collect::<Base>();
        let second = login("second", 0);
        let mut broken = Vec::new();
        for rotated in 0..8usize {
            for present in 0..8usize {
                let source: Vec<_> = second
                    .iter()
                    .enumerate()
                    .filter(|(at, _)| (present >> at) & 1 == 1)
                    .map(|(_, cookie)| cookie.clone())
                    .collect();
                for to in [PageEngine::Chromium, PageEngine::Webkit] {
                    for wins in [false, true] {
                        let dest = login("first", rotated);
                        let merged = merge_site_cookies(
                            &source,
                            &dest,
                            &base,
                            &mut BTreeMap::new(),
                            1.0,
                            SourceWins::when_one_side_missing(wins),
                            to,
                            |_| true,
                        );
                        let jar = after(&dest, &merged);
                        let sessions: HashSet<_> = jar
                            .iter()
                            .filter_map(|value| value.split(':').next())
                            .collect();
                        let signs_out = present == 0;
                        let left = jar.iter().filter(|value| *value == "first:0").count();
                        if sessions.len() > 1 || (signs_out && left > 0) {
                            broken.push(format!(
                                "source {present:03b} into {to:?}, rotated {rotated:03b}, newer {wins}: {jar:?}"
                            ));
                        }
                    }
                }
            }
        }
        assert!(
            broken.is_empty(),
            "{} broken:\n{}",
            broken.len(),
            broken.join("\n")
        );
    }

    #[test]
    fn an_unsplit_login_still_switches_and_signs_out_across_engines() {
        let dest = login("first", 0);
        let base = cookie_map(&dest, 1.0)
            .iter()
            .map(|(key, cookie)| (key.clone(), cookie_fingerprint(cookie)))
            .collect::<Base>();
        for (source, left) in [(login("second", 0), 3), (Vec::new(), 0)] {
            for to in [PageEngine::Chromium, PageEngine::Webkit] {
                let merged = merge_site_cookies(
                    &source,
                    &dest,
                    &base,
                    &mut BTreeMap::new(),
                    1.0,
                    SourceWins::when_one_side_missing(false),
                    to,
                    |_| true,
                );
                let jar = after(&dest, &merged);
                assert_eq!(jar.len(), left);
                assert!(jar.iter().all(|value| value == "second:0"));
            }
        }
    }
}
