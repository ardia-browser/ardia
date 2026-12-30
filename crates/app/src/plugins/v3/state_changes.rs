use std::collections::{BTreeSet, HashMap};

use serde_json::{Value, json};
use state::{BrowserState, ProfileId};

pub(super) type Event = (&'static str, Value);

const FLAG_TOPICS: [(&str, &str); 8] = [
    ("groups", "groupsChanged"),
    ("splits", "splitsChanged"),
    ("profiles", "profilesChanged"),
    ("settings", "settingsChanged"),
    ("history", "historyChanged"),
    ("bookmarks", "bookmarksChanged"),
    ("downloads", "downloadsChanged"),
    ("closed", "closedChanged"),
];

#[derive(Default)]
pub(super) struct Changed {
    pub tabs: Vec<String>,
    pub removed_tabs: Vec<String>,
    pub windows: Vec<String>,
    pub window_topic: bool,
    pub flags: [bool; FLAG_TOPICS.len()],
}

impl Changed {
    pub fn event(self) -> Option<Event> {
        let mut topics = Vec::new();
        if !self.tabs.is_empty() || !self.removed_tabs.is_empty() {
            topics.push("tabs");
        }
        if self.window_topic {
            topics.push("windows");
        }
        let flags = || FLAG_TOPICS.iter().zip(self.flags);
        topics.extend(flags().filter(|(_, on)| *on).map(|((topic, _), _)| *topic));
        if topics.is_empty() {
            return None;
        }
        let mut payload = json!({
            "topics": topics,
            "changedTabs": self.tabs,
            "removedTabs": self.removed_tabs,
            "changedWindows": self.windows,
        });
        for ((_, key), on) in flags() {
            payload[key] = on.into();
        }
        Some(("changed", payload))
    }
}

pub(super) fn deleted_history(
    state: &BrowserState,
    counts: &mut HashMap<String, usize>,
    deleted_profiles: &[ProfileId],
    private_windows: bool,
) -> Vec<(String, Event)> {
    let mut events = Vec::new();
    let mut push = |profile: &str, before: usize, now: usize| {
        let payload = json!({
            "profile": profile,
            "beforeCount": before,
            "afterCount": now,
            "cleared": now == 0,
        });
        events.push((profile.to_owned(), ("historyDeleted", payload)));
    };
    let before = |profile: &str| counts.get(profile).copied().unwrap_or(0);
    let now = |profile: &str| {
        state
            .history
            .get(profile)
            .map_or(0, |history| history.len())
    };
    let mut asked: BTreeSet<String> = BTreeSet::new();
    for profile in deleted_profiles {
        if !private_windows && profile.is_incognito() {
            continue;
        }
        let engine = state.engine_profile(profile);
        if asked.insert(engine.clone()) {
            push(&engine, before(&engine), now(&engine));
        }
    }
    for (profile, history) in state.history.iter() {
        if !asked.contains(profile) && history.len() < before(profile) {
            push(profile, before(profile), history.len());
        }
    }
    for (profile, before) in counts.iter() {
        if !asked.contains(profile) && *before > 0 && !state.history.contains_key(profile) {
            push(profile, *before, 0);
        }
    }
    *counts = history_counts(state);
    events
}

pub(super) fn history_counts(state: &BrowserState) -> HashMap<String, usize> {
    state
        .history
        .iter()
        .map(|(profile, history)| (profile.clone(), history.len()))
        .collect()
}

pub(super) fn profile_ids(state: &BrowserState, private_windows: bool) -> BTreeSet<String> {
    state
        .profiles
        .keys()
        .filter(|id| private_windows || !id.is_incognito())
        .map(|id| id.to_string())
        .collect()
}
