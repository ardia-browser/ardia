use std::collections::HashMap;

use ardia_engine::{EngineTabId, ServiceEvent, TabInfo};
use ardia_state::groups::GroupColor;
use ardia_state::{Action, BrowserState, GroupPatch, ProfileId, TabId, WindowId};
use serde::Deserialize;

use crate::coordinator::AppCoordinator;
use crate::maps::BiMap;
use crate::reconcile::{canonical_profile_folder, chromium_profile_folder};

#[derive(Default)]
pub(crate) struct ChromiumGroups {
    pub(crate) sessions: BiMap<TabId, i32>,
    watching: bool,
    strips: HashMap<StripKey, Seen>,
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct StripKey {
    window: i32,
    folder: String,
    private: bool,
}

#[derive(Deserialize)]
struct Strip {
    tabs: Vec<StripTab>,
    groups: Vec<Visuals>,
}

#[derive(Deserialize)]
struct StripTab {
    tab: i32,
    group: Option<String>,
    pinned: bool,
}

#[derive(Clone, Deserialize, PartialEq)]
struct Visuals {
    id: String,
    title: String,
    color: GroupColor,
    collapsed: bool,
}

#[derive(Default)]
struct Seen {
    groups: Vec<Group>,
    pending: Option<Strip>,
}

#[derive(PartialEq)]
struct Group {
    window: WindowId,
    profile: ProfileId,
    visuals: Visuals,
    members: Vec<TabId>,
    before: Option<TabId>,
    whole_strip: bool,
}

impl Group {
    fn matches(&self, other: &Self) -> bool {
        self.window == other.window
            && self.profile == other.profile
            && self.visuals.id == other.visuals.id
    }
}

impl Strip {
    fn resolve(
        &self,
        key: &StripKey,
        state: &BrowserState,
        sessions: &BiMap<TabId, i32>,
    ) -> (Vec<Group>, bool) {
        let mut pending = false;
        let mut groups = Vec::<Group>::new();
        let mut next = HashMap::new();
        let mut positions = HashMap::new();
        let visuals: HashMap<_, _> = self.groups.iter().map(|g| (g.id.as_str(), g)).collect();
        for row in self.tabs.iter().rev().filter(|row| !row.pinned) {
            let Some(id) = sessions.by_right(&row.tab) else {
                pending |= row.group.is_some() && row.tab > 0;
                continue;
            };
            let Some(tab) = state.tab(id.as_str()) else {
                continue;
            };
            let profile = &tab.profile_id;
            if tab.live.peek
                || tab.pin.is_some()
                || profile.is_incognito() != key.private
                || canonical_profile_folder(state, &profile.suggestion_source()) != key.folder
                || state.group_of(id.as_str()).is_some_and(|g| g.pinned)
            {
                continue;
            }
            let owner = (&tab.window_id, profile);
            let before = next.insert(owner, id.clone());
            let Some(token) = row.group.as_deref().filter(|token| !token.is_empty()) else {
                continue;
            };
            let Some(&visuals) = visuals.get(token) else {
                continue;
            };
            let index = positions.entry((owner, token)).or_insert_with(|| {
                groups.push(Group {
                    window: tab.window_id.clone(),
                    profile: profile.clone(),
                    visuals: visuals.clone(),
                    members: Vec::new(),
                    before,
                    whole_strip: false,
                });
                groups.len() - 1
            });
            groups[*index].members.push(id.clone());
        }
        for group in &mut groups {
            group.members.reverse();
            group.whole_strip = group.before.is_none()
                && next.get(&(&group.window, &group.profile)) == group.members.first();
        }
        (groups, pending)
    }
}

impl AppCoordinator {
    pub(crate) fn watch_chromium_groups(&self, profile: &ProfileId) {
        if profile.is_incognito() || self.bridge.lock().chromium_groups.watching {
            return;
        }
        let Some(path) = self.service_profile_dir(profile) else {
            return;
        };
        let Some(engine) = self.engine() else { return };
        self.bridge.lock().chromium_groups.watching = true;
        let reply = engine.call_service("ac_tabs_watch", &path, "{}");
        let weak = self.weak();
        self.spawn(async move {
            if let Err(problem) = reply.await {
                if let Some(app) = weak.upgrade() {
                    app.bridge.lock().chromium_groups.watching = false;
                }
                log::debug!("couldn't watch Chromium tab groups: {problem}");
            }
        });
    }

    pub(crate) fn note_inserted_group_tab(&self, tab: &TabId, engine_tab: EngineTabId) {
        let known = self
            .bridge
            .lock()
            .chromium_groups
            .sessions
            .by_left(tab)
            .is_some();
        if !known
            && let Some(info) = self
                .engine()
                .and_then(|engine| engine.tab_info(engine_tab).ok())
        {
            self.note_group_tab(tab, &info);
        }
    }

    pub(crate) fn note_group_tab(&self, tab: &TabId, info: &TabInfo) {
        if info.tab_id <= 0 || info.closed {
            return;
        }
        let waiting = {
            let mut bridge = self.bridge.lock();
            let groups = &mut bridge.chromium_groups;
            if groups.sessions.by_left(tab) == Some(&info.tab_id) {
                return;
            }
            groups.sessions.insert(tab.clone(), info.tab_id);
            groups.strips.iter_mut().find_map(|(key, seen)| {
                seen.pending
                    .take_if(|strip| {
                        strip
                            .tabs
                            .iter()
                            .any(|row| row.tab == info.tab_id && row.group.is_some())
                    })
                    .map(|strip| (key.clone(), strip))
            })
        };
        if let Some((key, strip)) = waiting {
            self.apply_strip(key, strip);
        }
    }

    pub(crate) fn chromium_strip_changed(&self, event: ServiceEvent) {
        let Some(window) = event.payload["window"]
            .as_i64()
            .and_then(|id| i32::try_from(id).ok())
        else {
            return;
        };
        let key = StripKey {
            window,
            folder: chromium_profile_folder(crate::history_sync::event_profile_folder(&event)),
            private: event.off_the_record,
        };
        if event.payload["closed"] == true {
            self.bridge.lock().chromium_groups.strips.remove(&key);
            return;
        }
        if event.payload["groups"]
            .as_array()
            .is_some_and(Vec::is_empty)
            && !self.bridge.lock().chromium_groups.strips.contains_key(&key)
        {
            return;
        }
        if let Ok(strip) = serde_json::from_value(event.payload) {
            self.apply_strip(key, strip);
        }
    }

    fn apply_strip(&self, key: StripKey, strip: Strip) {
        let state = self.store().snapshot();
        let (groups, pending, previous) = {
            let mut bridge = self.bridge.lock();
            let sync = &mut bridge.chromium_groups;
            let (groups, pending) = strip.resolve(&key, &state, &sync.sessions);
            let mut previous = sync.strips.remove(&key).unwrap_or_default();
            for group in &mut previous.groups {
                group
                    .members
                    .retain(|id| sync.sessions.by_left(id).is_some());
            }
            (groups, pending, previous.groups)
        };
        for old in &previous {
            let current = groups.iter().find(|g| g.matches(old));
            if current.is_some_and(|g| g.members == old.members) {
                continue;
            }
            let leaving: Vec<_> = old
                .members
                .iter()
                .filter(|id| {
                    current.is_none_or(|g| !g.members.contains(id))
                        && state.group_of(id.as_str()).is_some_and(|g| {
                            g.window_id == old.window
                                && g.profile_id == old.profile
                                && !g.pinned
                                && g.chromium_group_id() == Some(&old.visuals.id)
                        })
                })
                .cloned()
                .collect();
            if !leaving.is_empty() {
                self.dispatch_quietly(Action::RemoveFromGroups { tabs: leaving });
            }
        }
        for group in &groups {
            let old = previous.iter().find(|g| g.matches(group));
            if old != Some(group) {
                self.apply_chromium_group(group, old);
            }
        }
        if pending || !groups.is_empty() {
            self.bridge.lock().chromium_groups.strips.insert(
                key,
                Seen {
                    groups,
                    pending: pending.then_some(strip),
                },
            );
        }
    }

    fn apply_chromium_group(&self, group: &Group, old: Option<&Group>) {
        let state = self.store().snapshot();
        let visuals = &group.visuals;
        let existing = state.groups.values().find(|g| {
            g.window_id == group.window
                && g.profile_id == group.profile
                && g.chromium_group_id() == Some(&visuals.id)
        });
        let mut members = Vec::with_capacity(group.members.len());
        let mut joining = Vec::new();
        for id in &group.members {
            match state.group_of(id.as_str()) {
                Some(g) if existing.is_none_or(|e| e.id != g.id) => continue,
                None if existing.is_some() => joining.push(id.clone()),
                _ => {}
            }
            members.push(id.clone());
        }
        if members.is_empty() {
            return;
        }
        let id = if let Some(existing) = existing {
            if existing.pinned {
                return;
            }
            if !joining.is_empty() {
                self.dispatch_quietly(Action::AddToGroup {
                    group: existing.id.clone(),
                    tabs: joining,
                });
            }
            existing.id.clone()
        } else {
            let Some(id) = self
                .dispatch_quietly(Action::CreateGroup {
                    tabs: members.clone(),
                    name: visuals.title.clone(),
                })
                .and_then(|out| out.group)
            else {
                return;
            };
            id
        };
        let last = old.filter(|_| existing.is_some()).map(|g| &g.visuals);
        if last != Some(visuals) {
            self.dispatch_quietly(Action::UpdateGroup {
                group: id,
                patch: GroupPatch {
                    chromium_group_id: existing.is_none().then(|| visuals.id.clone()),
                    name: last
                        .is_none_or(|v| v.title != visuals.title)
                        .then(|| visuals.title.clone()),
                    color: last
                        .is_none_or(|v| v.color != visuals.color)
                        .then_some(Some(visuals.color)),
                    collapsed: last
                        .is_none_or(|v| v.collapsed != visuals.collapsed)
                        .then_some(visuals.collapsed),
                    ..GroupPatch::default()
                },
            });
        }
        if old.is_none_or(|g| g.before != group.before || g.members != group.members)
            && let Some(window) = self.store().snapshot().window(group.window.as_str())
        {
            let before = if group.whole_strip {
                window
                    .tab_ids
                    .iter()
                    .skip_while(|id| !members.contains(id))
                    .find(|id| !members.contains(id))
            } else {
                group.before.as_ref()
            };
            if in_position(&window.tab_ids, &members, before) {
                return;
            }
            self.dispatch_quietly(Action::MoveTabs {
                tabs: members,
                window: group.window.clone(),
                before: before.cloned(),
            });
        }
    }
}

fn in_position(order: &[TabId], members: &[TabId], before: Option<&TabId>) -> bool {
    let end = before
        .and_then(|id| order.iter().position(|t| t == id))
        .unwrap_or(order.len());
    order[..end].ends_with(members)
}
