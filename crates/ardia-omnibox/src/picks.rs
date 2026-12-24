use crate::Millis;
use crate::suggest::page_key;
use crate::typed_redirects::{MAX_URL_BYTES, is_http_url, normalized_url};
use indexmap::IndexMap;
use serde_json::{Map, Value, json};
use std::collections::HashSet;

pub const MAX_PER_PROFILE: usize = 500;
pub const MAX_PROFILES: usize = 256;
pub const MAX_TEXT_CHARS: usize = 64;
pub const PICKS_TO_LEAD: f64 = 2.0;
pub const MAX_HITS: f64 = 20.0;
const LOST_TO_ANOTHER: f64 = 0.5;
const FORGOTTEN_BELOW: f64 = 0.1;
const FADED_BELOW: f64 = 0.25;
const WEEK_MS: f64 = 7.0 * 86_400_000.0;

#[derive(Clone, Debug, PartialEq)]
pub struct Pick {
    pub text: String,
    pub url: Option<String>,
    pub hits: f64,
    pub last_used: Millis,
}

impl Pick {
    fn score(&self, now: Millis) -> f64 {
        let weeks = now.saturating_sub(self.last_used).max(0) as f64 / WEEK_MS;
        let half_life = (0.8 + self.hits * 0.2).min(5.0);
        self.hits * 0.5_f64.powf(weeks / half_life)
    }

    fn leads(&self, now: Millis) -> Option<f64> {
        let score = self.score(now);
        (self.hits >= PICKS_TO_LEAD && score >= FADED_BELOW).then_some(score)
    }

    fn is_page(&self, key: &str) -> bool {
        self.url.as_deref().is_some_and(|url| page_key(url) == key)
    }

    fn parse(raw: &Value) -> Option<Pick> {
        let text = pick_text(raw.get("text")?.as_str()?)?;
        let url = match raw.get("url") {
            None | Some(Value::Null) => None,
            Some(url) => Some(page_url(url.as_str()?)?),
        };
        let hits = raw.get("hits")?.as_f64()?;
        let last_used = raw.get("lastUsed")?.as_i64()?.max(0);
        (hits.is_finite() && hits >= FORGOTTEN_BELOW).then_some(Pick {
            text,
            url,
            hits: hits.min(MAX_HITS),
            last_used,
        })
    }

    fn to_value(&self) -> Value {
        json!({
            "text": self.text,
            "url": self.url,
            "hits": self.hits,
            "lastUsed": self.last_used,
        })
    }
}

fn page_url(url: &str) -> Option<String> {
    let url = normalized_url(url);
    (url.len() <= MAX_URL_BYTES && is_http_url(&url)).then_some(url)
}

pub fn pick_text(typed: &str) -> Option<String> {
    let words: Vec<String> = typed.split_whitespace().map(str::to_lowercase).collect();
    let text = words.join(" ");
    let asks = text.is_empty()
        || text.starts_with('?')
        || text.chars().count() > MAX_TEXT_CHARS
        || crate::url::fixup_url(&text).is_some();
    (!asks).then_some(text)
}

fn starts_most_of(typed: &str, text: &str) -> bool {
    let typed_chars = typed.chars().count();
    typed != text
        && typed_chars >= 2
        && text.starts_with(typed)
        && typed_chars * 2 >= text.chars().count()
}

fn strongest<'a>(rows: impl Iterator<Item = &'a Pick>, now: Millis) -> Option<&'a Pick> {
    rows.filter_map(|row| Some((row.leads(now)?, row)))
        .max_by(|(a, x), (b, y)| a.total_cmp(b).then(x.last_used.cmp(&y.last_used)))
        .map(|(_, row)| row)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChosenRow {
    pub text: String,
    pub url: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LearnedPick<'a> {
    pub url: &'a str,
    pub exact: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Picks {
    profiles: IndexMap<String, Vec<Pick>>,
}

impl Picks {
    pub fn from_value(doc: Option<&Value>) -> Picks {
        let mut profiles = IndexMap::new();
        let listed = doc.and_then(Value::as_object);
        for (engine, rows) in listed.into_iter().flatten().take(MAX_PROFILES) {
            let mut seen = HashSet::new();
            let mut valid: Vec<Pick> = rows
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Pick::parse)
                .filter(|row| seen.insert((row.text.clone(), row.url.as_deref().map(page_key))))
                .collect();
            settle(&mut valid);
            if !valid.is_empty() {
                profiles.insert(engine.clone(), valid);
            }
        }
        Picks { profiles }
    }

    pub fn to_value(&self) -> Value {
        let profiles: Map<String, Value> = self
            .profiles
            .iter()
            .map(|(engine, rows)| {
                let rows = rows.iter().map(Pick::to_value).collect();
                (engine.clone(), Value::Array(rows))
            })
            .collect();
        Value::Object(profiles)
    }

    pub fn is_empty(&self) -> bool {
        self.profiles.is_empty()
    }

    pub fn of(&self, engine: &str) -> &[Pick] {
        self.profiles.get(engine).map_or(&[], Vec::as_slice)
    }

    pub fn leading(&self, engine: &str, typed: &str, now: Millis) -> Option<LearnedPick<'_>> {
        let rows = self.of(engine);
        if rows.is_empty() {
            return None;
        }
        let typed = pick_text(typed)?;
        let same = rows.iter().filter(|row| row.text == typed);
        let longer = rows.iter().filter(|row| starts_most_of(&typed, &row.text));
        let best = strongest(same, now).or_else(|| strongest(longer, now))?;
        Some(LearnedPick {
            url: best.url.as_deref()?,
            exact: best.text == typed,
        })
    }

    pub fn record(&mut self, engine: &str, typed: &str, url: Option<&str>, at: Millis) -> bool {
        let Some(text) = pick_text(typed) else {
            return false;
        };
        let url = url.and_then(page_url);
        let corrects = || self.leading(engine, &text, at).is_some();
        if url.is_none() && !corrects() && !self.of(engine).iter().any(|r| r.text == text) {
            return false;
        }
        if !self.profiles.contains_key(engine) && self.profiles.len() >= MAX_PROFILES {
            return false;
        }
        let key = url.as_deref().map(page_key);
        let rows = self.profiles.entry(engine.to_owned()).or_default();
        let mut hits = 1.0;
        rows.retain_mut(|row| {
            if row.text != text {
                return true;
            }
            let same = match &key {
                Some(key) => row.is_page(key),
                None => row.url.is_none(),
            };
            if same {
                hits = (row.hits + 1.0).min(MAX_HITS);
                return false;
            }
            row.hits *= LOST_TO_ANOTHER;
            row.hits >= FORGOTTEN_BELOW
        });
        rows.push(Pick {
            text,
            url,
            hits,
            last_used: at,
        });
        settle(rows);
        if rows.is_empty() {
            self.profiles.shift_remove(engine);
        }
        true
    }

    fn retain(&mut self, engine: &str, keep: impl Fn(&Pick) -> bool) -> bool {
        let Some(rows) = self.profiles.get_mut(engine) else {
            return false;
        };
        let before = rows.len();
        rows.retain(keep);
        settle(rows);
        let changed = rows.len() != before;
        if rows.is_empty() {
            self.profiles.shift_remove(engine);
        }
        changed
    }

    pub fn remove_urls(&mut self, engine: &str, urls: &[String]) -> bool {
        let gone: HashSet<String> = urls
            .iter()
            .map(|url| page_key(&normalized_url(url)))
            .collect();
        self.retain(engine, |row| {
            !row.url
                .as_deref()
                .is_some_and(|url| gone.contains(&page_key(url)))
        })
    }

    pub fn clear_between(&mut self, engine: &str, since: Millis, until: Millis) -> bool {
        self.retain(engine, |row| row.last_used < since || row.last_used > until)
    }

    pub fn forget(&mut self, engine: &str) -> bool {
        self.profiles.shift_remove(engine).is_some()
    }
}

fn settle(rows: &mut Vec<Pick>) {
    rows.sort_by_key(|row| std::cmp::Reverse(row.last_used));
    rows.truncate(MAX_PER_PROFILE);
    let learned: Vec<String> = rows
        .iter()
        .filter(|row| row.url.is_some())
        .map(|row| row.text.clone())
        .collect();
    rows.retain(|row| {
        let corrects = |text: &String| *text == row.text || starts_most_of(&row.text, text);
        row.url.is_some() || learned.iter().any(corrects)
    });
}

#[cfg(test)]
mod tests;
