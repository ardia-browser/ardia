use super::times::Times;
use crate::TabId;
use crate::model::Millis;
use crate::state::{BrowserState, TabMap};
use crate::tab_share::family_key;
use std::collections::HashMap;
use std::sync::Arc;

const SHARDS: usize = 64;

#[derive(Clone, Debug, Default)]
pub struct Deselected {
    at: Times<Arc<str>, SHARDS>,
    families: Option<Arc<Families>>,
}

#[cfg(test)]
impl PartialEq for Deselected {
    fn eq(&self, other: &Self) -> bool {
        self.at == other.at
    }
}

#[derive(Debug)]
struct Families {
    tabs: TabMap,
    pinned: Arc<HashMap<String, Vec<TabId>>>,
}

impl Families {
    fn of(tabs: &TabMap) -> Families {
        let mut pinned: HashMap<String, Vec<TabId>> = HashMap::new();
        for t in tabs.values().filter(|t| t.pin_key.is_some()) {
            pinned.entry(family_key(t)).or_default().push(t.id.clone());
        }
        Families {
            tabs: tabs.clone(),
            pinned: Arc::new(pinned),
        }
    }

    fn members<'a>(&'a self, key: &'a str) -> impl Iterator<Item = &'a str> {
        key.match_indices('\u{1}')
            .filter_map(move |(split, _)| {
                let t = self.tabs.get(&key[split + 1..])?;
                (t.pin_key.is_none() && t.profile_id.as_str() == &key[..split])
                    .then_some(t.id.as_str())
            })
            .chain(
                self.pinned
                    .get(key)
                    .into_iter()
                    .flatten()
                    .map(TabId::as_str),
            )
    }

    fn holds(&self, key: &str) -> bool {
        self.tabs.contains_key(key) || self.members(key).next().is_some()
    }

    fn follow(&self, tabs: &TabMap) -> (Families, Vec<String>) {
        let mut pinned = Arc::clone(&self.pinned);
        let mut left = Vec::new();
        for id in tabs.changed_ids(&self.tabs) {
            let was = self.tabs.get(&id);
            let now = tabs.get(&id);
            if was.map(|t| (t.profile_id.as_str(), t.pin_key.as_deref()))
                == now.map(|t| (t.profile_id.as_str(), t.pin_key.as_deref()))
            {
                continue;
            }
            if let Some(was) = was {
                let key = family_key(was);
                if was.pin_key.is_some() {
                    let members = Arc::make_mut(&mut pinned);
                    if let Some(ids) = members.get_mut(&key) {
                        ids.retain(|member| *member != id);
                        if ids.is_empty() {
                            members.remove(&key);
                        }
                    }
                }
                left.push(key);
                if now.is_none() {
                    left.push(id.as_str().to_owned());
                }
            }
            if let Some(now) = now.filter(|t| t.pin_key.is_some()) {
                Arc::make_mut(&mut pinned)
                    .entry(family_key(now))
                    .or_default()
                    .push(id.clone());
            }
        }
        (
            Families {
                tabs: tabs.clone(),
                pinned,
            },
            left,
        )
    }
}

impl Deselected {
    pub fn note(&mut self, s: &BrowserState, ids: &[TabId], at: Millis) {
        let families = match self.families.take() {
            Some(was) => {
                let (families, left) = was.follow(&s.tabs);
                for key in left.iter().filter(|key| !families.holds(key)) {
                    self.at.remove(key.as_str());
                }
                families
            }
            None => {
                let families = Families::of(&s.tabs);
                self.at.retain(|key| families.holds(key));
                families
            }
        };
        for t in ids.iter().filter_map(|id| s.tabs.get(id)) {
            let key = family_key(t);
            for member in families.members(&key) {
                self.at.insert(Arc::from(member), at);
            }
            self.at.insert(Arc::from(key), at);
        }
        self.families = Some(Arc::new(families));
    }

    pub(super) fn of(&self, key: &str) -> Millis {
        self.at.get(key).unwrap_or(0)
    }

    #[cfg(test)]
    pub(crate) fn entries(&self) -> HashMap<String, Millis> {
        self.at.iter().map(|(k, at)| (k.to_string(), at)).collect()
    }
}

#[cfg(test)]
mod tests;
