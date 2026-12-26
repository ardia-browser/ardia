use super::boost::Boost;
use super::valid::valid_boost;
use indexmap::IndexMap;
use serde_json::{Map, Value, json};
use std::collections::{BTreeSet, HashSet};
use std::sync::Arc;

pub const VERSION: u64 = 1;
pub const PREFIX: &str = "boosts-";
pub const SUFFIX: &str = ".json";

pub fn document_name(key: &str) -> String {
    format!("{PREFIX}{key}{SUFFIX}")
}

fn is_aside(key: &str) -> bool {
    let mut parts = key.rsplitn(3, '-');
    let digits = |part: Option<&str>| {
        part.is_some_and(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
    };
    digits(parts.next())
        && digits(parts.next())
        && parts
            .next()
            .is_some_and(|head| head.ends_with("-unreadable"))
}

pub fn key_of_document(name: &str) -> Option<&str> {
    name.strip_prefix(PREFIX)?
        .strip_suffix(SUFFIX)
        .filter(|key| !key.is_empty() && !is_aside(key))
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Boosts {
    lists: IndexMap<String, Arc<Vec<Boost>>>,
    gone: BTreeSet<String>,
}

impl Boosts {
    pub fn from_doc(doc: &Map<String, Value>) -> Vec<Boost> {
        let mut seen = HashSet::new();
        doc.get("boosts")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|raw| {
                let id = raw.get("id")?.as_str().filter(|id| !id.is_empty())?;
                if seen.contains(id) {
                    return None;
                }
                let boost = valid_boost(id, raw)?;
                seen.insert(id.to_owned());
                Some(boost)
            })
            .collect()
    }

    pub fn doc_of(list: &[Boost]) -> Value {
        json!({ "boosts": list.iter().map(Boost::to_value).collect::<Vec<_>>() })
    }

    pub fn of(&self, key: &str) -> &[Boost] {
        self.lists.get(key).map_or(&[], |list| list.as_slice())
    }

    pub fn lists(&self) -> impl Iterator<Item = (&str, &[Boost])> {
        self.lists
            .iter()
            .map(|(key, list)| (key.as_str(), list.as_slice()))
    }

    pub fn gone(&self) -> impl Iterator<Item = &str> {
        self.gone.iter().map(String::as_str)
    }

    pub fn is_empty(&self) -> bool {
        self.lists.values().all(|list| list.is_empty())
    }

    pub fn set(&mut self, key: &str, list: Vec<Boost>) -> bool {
        if self.lists.get(key).is_some_and(|kept| **kept == list)
            || (list.is_empty() && !self.lists.contains_key(key))
        {
            return false;
        }
        self.gone.remove(key);
        self.lists.insert(key.to_owned(), Arc::new(list));
        true
    }

    pub fn load(&mut self, key: &str, list: Vec<Boost>) {
        self.lists.insert(key.to_owned(), Arc::new(list));
    }

    pub fn forget(&mut self, key: &str) -> bool {
        let had = self.lists.shift_remove(key).is_some();
        if had {
            self.gone.insert(key.to_owned());
        }
        had
    }
}
