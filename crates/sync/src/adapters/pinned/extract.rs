use std::collections::{HashMap, HashSet};

use serde_json::{Value, json};
use state::groups::{self, GroupColor};
use state::model::TabPin;
use state::sync_engine::IndexMap;
use state::sync_engine::assign_positions;
use state::sync_engine::scope::{ExtractContext, Extraction, ScopeState};
use state::{BrowserState, ProfileId};

use super::homes::is_local_file;
use super::{
    PIN_GROUP, PIN_HOME, PIN_NEST_GROUP, PIN_NEST_TAB, PIN_ROW, PIN_TAB, choice_still_out, choices,
    group_choice_key, home_window, is_row, legacy_color, pin_sync, place_choice_key,
    settle_choices, windows_home_first,
};
use crate::adapters::CycleContext;

#[derive(Clone, Debug)]
pub struct PinInfo {
    pub key: String,
    pub url: String,
    pub title: String,
    pub custom_title: Option<String>,
    pub custom_icon: Option<String>,
    pub pin: Option<TabPin>,
    pub pinned_url: Option<String>,
}

#[derive(Clone, Debug)]
enum Node {
    Pin(PinInfo),
    Group(String),
}

#[derive(Clone, Debug)]
struct Info {
    name: String,
    icon: Option<String>,
    color: Option<GroupColor>,
}

#[derive(Default)]
struct Area {
    top: Vec<Node>,
    inside: HashMap<String, Vec<Node>>,
    info: IndexMap<String, Info>,
}

impl Area {
    fn enter(&mut self, chain: &[(String, Info)]) {
        for (i, (key, info)) in chain.iter().enumerate() {
            if self.info.contains_key(key) {
                continue;
            }
            let parent = i.checked_sub(1).map(|p| chain[p].0.clone());
            self.info.insert(key.clone(), info.clone());
            self.inside.insert(key.clone(), Vec::new());
            match parent {
                Some(parent) => self
                    .inside
                    .entry(parent)
                    .or_default()
                    .push(Node::Group(key.clone())),
                None => self.top.push(Node::Group(key.clone())),
            }
        }
    }

    fn flat(&self, key: &str) -> Vec<(PinInfo, String)> {
        let mut out = Vec::new();
        for n in self.inside.get(key).into_iter().flatten() {
            match n {
                Node::Pin(p) => out.push((p.clone(), key.to_owned())),
                Node::Group(g) => out.extend(self.flat(g)),
            }
        }
        out
    }
}

fn info_of_tab(t: &state::tabs::Tab) -> PinInfo {
    PinInfo {
        key: t.pin_key().to_owned(),
        url: t.saved_url().to_owned(),
        title: t.title.clone(),
        custom_title: t.custom_title.clone(),
        custom_icon: t.custom_icon.clone(),
        pin: t.pin.clone(),
        pinned_url: t.pinned_url.clone(),
    }
}

fn info_of_parked(p: &state::closed::ParkedTab) -> PinInfo {
    PinInfo {
        key: p.id.clone(),
        url: p.snapshot.saved_url().to_owned(),
        title: p.snapshot.title.clone(),
        custom_title: p.snapshot.custom_title.clone(),
        custom_icon: p.snapshot.custom_icon.clone(),
        pin: p.snapshot.pin.clone(),
        pinned_url: p.snapshot.pinned_url.clone(),
    }
}

fn opt(value: &Option<String>) -> Value {
    value.clone().map_or(Value::Null, Value::String)
}

pub fn pinned_values(
    s: &BrowserState,
    profile: &ProfileId,
    base: &dyn Fn(&str) -> Option<Value>,
    recorded: &HashMap<String, String>,
    now: i64,
) -> IndexMap<String, Value> {
    let local_depths = super::local_group_depths(s, profile, true);
    let nest_parent = |g: &str| {
        base(&format!("{PIN_NEST_GROUP}{g}"))
            .and_then(|v| v.get("p").and_then(Value::as_str).map(str::to_owned))
    };
    let mut area = Area::default();
    let pinned: Vec<_> = s
        .groups
        .values()
        .filter(|g| g.pinned && g.profile_id == *profile)
        .cloned()
        .collect();
    let mut by_depth: Vec<_> = pinned
        .iter()
        .map(|g| (g.clone(), groups::depth(&s.groups, g.id.as_str())))
        .collect();
    by_depth.sort_by_key(|(_, d)| *d);
    let mut pinned_group_of: HashMap<state::TabId, std::sync::Arc<state::groups::TabGroup>> =
        HashMap::new();
    for (g, _) in by_depth {
        for id in &g.tab_ids {
            pinned_group_of.insert(id.clone(), g.clone());
        }
    }
    let mut seen: HashSet<String> = HashSet::new();
    let home = home_window(s, profile);
    for w in windows_home_first(s, home.as_ref()) {
        for id in &w.tab_ids {
            let Some(t) = s.tabs.get(id) else { continue };
            if t.profile_id != *profile || seen.contains(t.pin_key()) {
                continue;
            }
            if t.pin.is_some() {
                area.top.push(Node::Pin(info_of_tab(t)));
            } else if let Some(g) = pinned_group_of.get(id) {
                let mut chain: Vec<(String, Info)> = groups::ancestors(&s.groups, g.id.as_str())
                    .into_iter()
                    .rev()
                    .filter_map(|x| s.groups.get(&x).cloned())
                    .filter(|x| x.pinned)
                    .map(|x| {
                        (
                            x.pin_key().to_owned(),
                            Info {
                                name: x.name.clone(),
                                icon: x.icon.clone(),
                                color: x.color,
                            },
                        )
                    })
                    .collect();
                chain.push((
                    g.pin_key().to_owned(),
                    Info {
                        name: g.name.clone(),
                        icon: g.icon.clone(),
                        color: g.color,
                    },
                ));
                area.enter(&chain);
                area.inside
                    .entry(g.pin_key().to_owned())
                    .or_default()
                    .push(Node::Pin(info_of_tab(t)));
            } else {
                continue;
            }
            seen.insert(t.pin_key().to_owned());
        }
    }
    if let Some(park) = s.persisted.parked_pins.get(profile) {
        let park_groups: HashMap<&str, &state::closed::ParkedGroup> =
            park.groups.iter().map(|g| (g.id.as_str(), g)).collect();
        let park_chain = |key: &str| -> Vec<(String, Info)> {
            let mut chain: Vec<(String, Info)> = Vec::new();
            let mut at = park_groups.get(key).copied();
            while let Some(g) = at {
                if chain.iter().any(|(k, _)| *k == g.id) {
                    break;
                }
                chain.insert(
                    0,
                    (
                        g.id.clone(),
                        Info {
                            name: g.name.clone(),
                            icon: g.icon.clone(),
                            color: g.color,
                        },
                    ),
                );
                at = g
                    .parent_id
                    .as_deref()
                    .and_then(|p| park_groups.get(p).copied());
            }
            chain
        };
        for p in &park.tabs {
            match &p.group_id {
                None => area.top.push(Node::Pin(info_of_parked(p))),
                Some(g) if park_groups.contains_key(g.as_str()) => {
                    area.enter(&park_chain(g));
                    area.inside
                        .entry(g.clone())
                        .or_default()
                        .push(Node::Pin(info_of_parked(p)));
                }
                Some(_) => {}
            }
        }
        for g in &park.groups {
            area.enter(&park_chain(&g.id));
        }
    }
    let sync = pin_sync(s, profile);
    let base_tab = |key: &str| base(&format!("{PIN_TAB}{key}"));
    let base_group = |key: &str| base(&format!("{PIN_GROUP}{key}"));
    let pin_value = |t: &PinInfo, group: Option<&str>, pos: &str| -> Value {
        let was = base_tab(&t.key);
        let was_g = was
            .as_ref()
            .and_then(|w| w.get("g"))
            .and_then(Value::as_str)
            .map(str::to_owned);
        let entry = was.as_ref().and(sync.get(&t.key));
        let waiting = group.is_none()
            && was_g.is_some()
            && entry.and_then(|e| e.get("g")).and_then(Value::as_str) == was_g.as_deref()
            && now
                < entry
                    .and_then(|e| e.get("w"))
                    .and_then(Value::as_f64)
                    .map_or(0, |w| w as i64);
        let home = t
            .pinned_url
            .as_deref()
            .filter(|u| !state::tabs::is_blank_address(u));
        let showing_file = is_local_file(&t.url);
        let url = match home {
            Some(home) if group.is_none() || showing_file || is_local_file(home) => home,
            _ => &t.url,
        };
        let title = if showing_file && !is_local_file(url) {
            ""
        } else {
            &t.title
        };
        let g = if waiting {
            was_g.map_or(Value::Null, Value::String)
        } else {
            group.map_or(Value::Null, |g| Value::String(g.to_owned()))
        };
        let pos = if waiting {
            was.as_ref()
                .and_then(|w| w.get("pos"))
                .cloned()
                .unwrap_or(Value::Null)
        } else {
            Value::String(pos.to_owned())
        };
        json!({ "g": g, "u": url, "t": opt(&t.custom_title), "i": opt(&t.custom_icon), "ti": title, "pos": pos })
    };
    let mut values: IndexMap<String, Value> = IndexMap::new();
    fn nest(area: &Area, key: &str, values: &mut IndexMap<String, Value>) {
        for n in area.inside.get(key).into_iter().flatten() {
            let Node::Group(g) = n else { continue };
            let info = &area.info[g];
            values.insert(
                format!("{PIN_NEST_GROUP}{g}"),
                json!({ "n": info.name, "i": opt(&info.icon), "c": legacy_color(info.color), "p": key }),
            );
            nest(area, g, values);
        }
    }
    let legacy_rank = |n: &Node| match n {
        Node::Pin(p) => usize::from(is_row(p.pin.as_ref())),
        Node::Group(_) => 2,
    };
    area.top.sort_by_key(legacy_rank);
    let existing: Vec<Option<String>> =
        area.top
            .iter()
            .map(|n| match n {
                Node::Pin(p) => base_tab(&p.key)
                    .filter(|v| v.get("g").is_none_or(Value::is_null))
                    .and_then(|v| v.get("pos").and_then(Value::as_str).map(str::to_owned)),
                Node::Group(g) => base_group(g)
                    .and_then(|v| v.get("pos").and_then(Value::as_str).map(str::to_owned)),
            })
            .collect();
    let positions = assign_positions(&existing.iter().map(Option::as_deref).collect::<Vec<_>>());
    for (i, n) in area.top.iter().enumerate() {
        match n {
            Node::Pin(p) => {
                values.insert(
                    format!("{PIN_TAB}{}", p.key),
                    pin_value(p, None, &positions[i]),
                );
            }
            Node::Group(g) => {
                let info = &area.info[g];
                values.insert(
                    format!("{PIN_GROUP}{g}"),
                    json!({ "n": info.name, "i": opt(&info.icon), "c": legacy_color(info.color), "pos": positions[i] }),
                );
                let members = area.flat(g);
                let existing: Vec<Option<String>> = members
                    .iter()
                    .map(|(p, _)| {
                        base_tab(&p.key)
                            .filter(|v| v.get("g").and_then(Value::as_str) == Some(g.as_str()))
                            .and_then(|v| v.get("pos").and_then(Value::as_str).map(str::to_owned))
                    })
                    .collect();
                let member_positions =
                    assign_positions(&existing.iter().map(Option::as_deref).collect::<Vec<_>>());
                for (j, (p, inner)) in members.iter().enumerate() {
                    values.insert(
                        format!("{PIN_TAB}{}", p.key),
                        pin_value(p, Some(g), &member_positions[j]),
                    );
                    if inner != g {
                        let key = format!("{PIN_NEST_TAB}{}", p.key);
                        let remote = base(&key)
                            .and_then(|v| v.get("g").and_then(Value::as_str).map(str::to_owned));
                        let shown = remote
                            .filter(|remote| {
                                super::folded_into(remote, &local_depths, recorded, nest_parent)
                                    .as_deref()
                                    == Some(inner.as_str())
                            })
                            .unwrap_or_else(|| inner.to_string());
                        values.insert(key, json!({ "g": shown }));
                    }
                }
                nest(&area, g, &mut values);
            }
        }
    }
    values
}

fn choice_of(key: &str) -> Option<String> {
    if let Some(g) = key.strip_prefix(PIN_GROUP) {
        return Some(group_choice_key(g));
    }
    key.strip_prefix(PIN_TAB).map(place_choice_key)
}

fn has_news(cx: &ExtractContext, key: &str) -> bool {
    let (Some(theirs), Some(was)) = (cx.remote(key), cx.base(key)) else {
        return false;
    };
    let changed = |field: &str| theirs.get(field) != was.get(field);
    let own_address = theirs.get("g").is_none_or(Value::is_null);
    theirs.is_null()
        || ["g", "pos", "t", "i"].into_iter().any(changed)
        || (own_address && changed("u"))
}

pub(super) fn lost_folder(scope: &ScopeState, was: &Value) -> bool {
    was["g"]
        .as_str()
        .and_then(|g| scope.records.get(&format!("{PIN_GROUP}{g}")))
        .is_some_and(|record| record.v.is_null())
}

fn pin_section(cx: &ExtractContext, id: &str) -> usize {
    usize::from(cx.base(&format!("{PIN_ROW}{id}")).and_then(|v| v.as_i64()) == Some(super::ROW))
}

fn reordered_pins(cx: &ExtractContext, values: &IndexMap<String, Value>) -> HashSet<String> {
    let mut sections = [Vec::new(), Vec::new()];
    for (key, value) in values {
        let Some(id) = key.strip_prefix(PIN_TAB) else {
            continue;
        };
        if !value["g"].is_null() {
            continue;
        }
        let Some(base) = cx.base(key) else { continue };
        if !base["g"].is_null() && !lost_folder(cx.state(), &base) {
            continue;
        }
        let Some(pos) = base["pos"].as_str() else {
            continue;
        };
        sections[pin_section(cx, id)].push((pos.to_owned(), key));
    }
    let mut moved = HashSet::new();
    for mut section in sections {
        for crossing in [std::cmp::Ordering::Less, std::cmp::Ordering::Greater] {
            let Some(mut bound) = section.first() else {
                continue;
            };
            for pin in &section {
                let order = pin
                    .0
                    .cmp(&bound.0)
                    .then_with(|| state::sync_engine::canon::utf16_order(pin.1, bound.1));
                if order == crossing {
                    moved.insert(pin.1.clone());
                } else {
                    bound = pin;
                }
            }
            section.reverse();
        }
    }
    moved
}

fn defer_ungrouping(
    cx: &ExtractContext,
    values: &mut IndexMap<String, Value>,
    kept: &HashSet<String>,
    apply_after_publish: &mut HashMap<String, Value>,
) -> HashSet<String> {
    let mut adjusted = HashSet::new();
    let mut pending = HashMap::new();
    for (key, value) in values.iter() {
        let Some(id) = key.strip_prefix(PIN_TAB) else {
            continue;
        };
        if !value["g"].is_null() || kept.contains(key) {
            continue;
        }
        let Some(was) = cx.base(key) else { continue };
        if !lost_folder(cx.state(), &was) || value["t"] != was["t"] || value["i"] != was["i"] {
            continue;
        }
        let home = super::synced_home(cx.base(&format!("{PIN_HOME}{id}")).as_ref());
        let address = home.as_deref().or_else(|| was["u"].as_str());
        let incoming = cx.remote(key).filter(|v| v["g"].is_null());
        if value["u"].as_str() == address || incoming.is_some_and(|v| v["u"] == value["u"]) {
            pending.insert(key.clone(), was);
        }
    }
    if pending.is_empty() {
        return adjusted;
    }
    let moved = reordered_pins(cx, values);
    pending.retain(|key, _| !moved.contains(key));
    if pending.is_empty() {
        return adjusted;
    }
    let mut sections = [Vec::new(), Vec::new()];
    for (key, value) in values {
        let Some(id) = key.strip_prefix(PIN_TAB) else {
            continue;
        };
        if !value["g"].is_null() {
            continue;
        }
        if let Some(was) = pending.remove(key) {
            *value = was;
        }
        sections[pin_section(cx, id)].push((key, value));
    }
    for mut section in sections {
        if section.iter().all(|(_, v)| v["g"].is_null())
            || section
                .iter()
                .map(|(_, v)| v["pos"].as_str())
                .is_sorted_by(|a, b| a < b)
        {
            continue;
        }
        let slots: Vec<_> = section
            .chunk_by_mut(|(_, a), (_, b)| {
                !a["g"].is_null() && !b["g"].is_null() && a["pos"] == b["pos"]
            })
            .collect();
        let anchors: Vec<_> = slots
            .iter()
            .map(|slot| {
                let (key, v) = &slot[0];
                if !v["g"].is_null() {
                    v["pos"].as_str().map(str::to_owned)
                } else {
                    cx.base(key)
                        .filter(|base| base["g"].is_null())
                        .and_then(|base| base["pos"].as_str().map(str::to_owned))
                }
            })
            .collect();
        let positions = assign_positions(&anchors.iter().map(Option::as_deref).collect::<Vec<_>>());
        for (slot, pos) in slots.into_iter().zip(positions) {
            for (key, value) in slot {
                if value["pos"] == pos {
                    continue;
                }
                if !value["g"].is_null() {
                    if let Some(remote) = cx.remote(key) {
                        if !remote.is_object()
                            || remote["g"] != value["g"]
                            || remote["pos"] != value["pos"]
                        {
                            continue;
                        }
                        if remote != *value {
                            let mut local = (**value).clone();
                            local["pos"] = Value::String(pos.clone());
                            apply_after_publish.insert((*key).clone(), local);
                            **value = remote.clone();
                        }
                    }
                    adjusted.insert((*key).clone());
                }
                value["pos"] = Value::String(pos.clone());
            }
        }
    }
    adjusted
}

fn names_a_local_file(pin: &Value) -> bool {
    let address = pin.get("u").and_then(Value::as_str);
    address.is_some_and(super::homes::is_local_file)
}

#[derive(Default)]
pub(super) struct LocalFilePins {
    pub(super) tabs: HashSet<String>,
    pub(super) groups: HashSet<String>,
}

impl LocalFilePins {
    pub(super) fn of(values: &IndexMap<String, Value>) -> Self {
        let mut files = Self::default();
        if !values
            .iter()
            .any(|(k, v)| k.starts_with(PIN_TAB) && names_a_local_file(v))
        {
            return files;
        }
        let mut shared = HashSet::new();
        for (k, v) in values {
            let Some(key) = k.strip_prefix(PIN_TAB) else {
                continue;
            };
            let groups = if names_a_local_file(v) {
                files.tabs.insert(k.clone());
                files.tabs.insert(format!("{PIN_NEST_TAB}{key}"));
                &mut files.groups
            } else {
                &mut shared
            };
            let inner = values.get(&format!("{PIN_NEST_TAB}{key}")).unwrap_or(v);
            let mut group = inner.get("g").and_then(Value::as_str);
            while let Some(g) = group {
                let nested = format!("{PIN_NEST_GROUP}{g}");
                if !groups.insert(nested.clone()) {
                    break;
                }
                groups.insert(format!("{PIN_GROUP}{g}"));
                group = values
                    .get(&nested)
                    .and_then(|v| v.get("p"))
                    .and_then(Value::as_str);
            }
        }
        files.groups.retain(|key| !shared.contains(key));
        files
    }

    fn hold(&self, k: &str) -> bool {
        self.tabs.contains(k) || self.groups.contains(k)
    }
}

pub fn extract_pinned(
    cycle: &CycleContext,
    profile: &ProfileId,
    cx: &ExtractContext,
) -> Option<Extraction> {
    let s = cycle.view.profile_view(profile)?;
    let recorded = super::recorded_folds(&s, profile, cx.state(), PIN_NEST_GROUP);
    let mut values = pinned_values(&s, profile, &|k| cx.base(k), &recorded, cx.now);
    let local_files = LocalFilePins::of(&values);
    values.retain(|k, _| !local_files.hold(k));
    let outgoing = super::told_pages::hold_told_pages(
        cycle,
        (&s, profile),
        (PIN_TAB, "ti"),
        &mut values,
        &|k| cx.base(k).filter(|v| !names_a_local_file(v)),
        &|k| !cx.has_pulled() || has_news(cx, k),
        cx.now,
    );
    super::removed_pins::note_left_over(cycle, profile, &s, cx.state(), &|k| cx.base(k));
    let chosen = choices(&s, profile);
    let shared = cx.state().records_with("pin:");
    let shared = || shared.iter().map(|(key, _)| *key);
    let republished: HashSet<String> = shared()
        .chain(values.keys())
        .filter(|k| k.starts_with("pin:") && !cx.queued(k))
        .filter(|k| choice_of(k).is_some_and(|c| choice_still_out(&chosen, &c, cx.stamp(k))))
        .cloned()
        .collect();
    let kept: HashSet<String> = shared()
        .chain(values.keys())
        .filter(|k| k.starts_with("pin:"))
        .filter(|k| choice_of(k).is_some_and(|c| choice_still_out(&chosen, &c, cx.stamp(k))))
        .cloned()
        .collect();
    let mut apply_after_publish = HashMap::new();
    let adjusted = defer_ungrouping(cx, &mut values, &kept, &mut apply_after_publish);
    let local_depths = super::local_group_depths(&s, profile, true);
    let folded: HashSet<String> = cx
        .state()
        .records_with(PIN_NEST_GROUP)
        .into_iter()
        .filter(|(_, record)| !record.v.is_null())
        .filter_map(|(k, _)| {
            let g = &k[PIN_NEST_GROUP.len()..];
            super::folded_into(g, &local_depths, &recorded, |g| {
                cx.remote(&format!("{PIN_NEST_GROUP}{g}"))
                    .and_then(|v| v.get("p").and_then(Value::as_str).map(str::to_owned))
            })
            .map(|_| k.clone())
        })
        .collect();
    let settle = chosen;
    let cycle = cycle.clone();
    let profile = profile.clone();
    let mut extraction = Extraction::of(values)
        .replacing(move |k| adjusted.contains(k))
        .ignoring(move |k| k.starts_with(PIN_ROW) || folded.contains(k) || local_files.hold(k))
        .republishing(move |k| republished.contains(k))
        .keeping_local(move |k| kept.contains(k))
        .on_published(move |keys| {
            outgoing.sent(&cycle, &profile, keys);
            let published: HashMap<String, String> = keys
                .iter()
                .filter(|k| k.starts_with("pin:"))
                .filter_map(|k| choice_of(k))
                .filter_map(|c| {
                    settle
                        .get(&c)
                        .and_then(Value::as_str)
                        .map(|v| (c, v.to_owned()))
                })
                .collect();
            settle_choices(&cycle, &profile, published);
        });
    extraction.apply_after_publish = apply_after_publish;
    Some(extraction)
}

#[cfg(test)]
mod tests {
    use super::super::ROW;
    use super::*;
    use state::closed::ParkedPins;
    use state::persistence::session::{LoadOptions, SessionData};
    use state::sync_engine::scope::{ScopeState, SyncRecord};
    use std::sync::Arc;

    const HOME: &str = "https://chat.example/channels/@me";

    #[test]
    fn only_automatic_ungrouping_waits_for_the_other_computers() {
        let key = format!("{PIN_TAB}mail");
        let was = json!({"g": "gone", "pos": "a1", "u": "https://chat.example/thread"});
        let mut scope = ScopeState::default();
        scope.put_base(&key, was.to_string());
        scope.put_base(&format!("{PIN_HOME}mail"), json!(HOME).to_string());
        scope.put_record(
            &format!("{PIN_GROUP}gone"),
            SyncRecord {
                h: "0000000000002-0000-other".into(),
                v: Value::Null,
                o: ("other".into(), 2),
            },
        );
        let cx = ExtractContext::new(&scope, 0);
        for edits in 0..32 {
            let mut local = json!({"g": null, "pos": "a0", "u": HOME, "ti": "Chat"});
            for (bit, field, text) in [
                (1, "t", "Handbook"),
                (2, "i", "star"),
                (4, "g", "new"),
                (8, "u", "https://chat.example/new"),
            ] {
                if edits & bit != 0 {
                    local[field] = json!(text);
                }
            }
            let mut kept = HashSet::new();
            if edits & 16 != 0 {
                kept.insert(key.clone());
            }
            let mut values = IndexMap::from([(key.clone(), local.clone())]);
            defer_ungrouping(&cx, &mut values, &kept, &mut HashMap::new());
            let expected = if edits == 0 { &was } else { &local };
            assert_eq!(&values[&key], expected, "edits={edits}");
        }
    }

    #[test]
    fn a_returning_pin_keeps_an_explicit_reorder_in_its_section() {
        let key = format!("{PIN_TAB}mail");
        let other = format!("{PIN_TAB}chat");
        for old in ["U", "V", "W"] {
            let mut scope = ScopeState::default();
            let was = json!({"g": "gone", "pos": old, "u": HOME});
            scope.put_base(&key, was.to_string());
            scope.put_base(
                &other,
                json!({"g": null, "pos": "V", "u": HOME}).to_string(),
            );
            scope.put_record(
                &format!("{PIN_GROUP}gone"),
                SyncRecord {
                    h: "0000000000002-0000-other".into(),
                    v: Value::Null,
                    o: ("other".into(), 2),
                },
            );
            for separate in [false, true] {
                if separate {
                    scope.put_base(&format!("{PIN_ROW}chat"), ROW.to_string());
                }
                let cx = ExtractContext::new(&scope, 0);
                for first in [true, false] {
                    if separate && !first {
                        continue;
                    }
                    let keys = if first {
                        [&key, &other]
                    } else {
                        [&other, &key]
                    };
                    let existing = keys.map(|id| (id == &other).then_some("V"));
                    let mut values = IndexMap::new();
                    for (id, pos) in keys.into_iter().zip(assign_positions(&existing)) {
                        values.insert(id.clone(), json!({"g": null, "pos": pos, "u": HOME}));
                    }
                    let local = values[&key].clone();
                    defer_ungrouping(&cx, &mut values, &HashSet::new(), &mut HashMap::new());
                    let moved = !separate && first != (old < "V");
                    let expected = if moved { &local } else { &was };
                    assert_eq!(&values[&key], expected, "{old} {first} {separate}");
                }
            }
        }
    }

    #[test]
    fn three_returning_pins_keep_every_order_without_publishing_untouched_pins() {
        let mut scope = ScopeState::default();
        let keys = ["a", "b", "c"].map(|id| format!("{PIN_TAB}{id}"));
        let base = ["G", "V", "d"].map(|pos| json!({"g": "gone", "pos": pos, "u": HOME}));
        for (key, value) in keys.iter().zip(&base) {
            scope.put_base(key, value.to_string());
        }
        scope.put_record(
            &format!("{PIN_GROUP}gone"),
            SyncRecord {
                h: "0000000000002-0000-other".into(),
                v: Value::Null,
                o: ("other".into(), 2),
            },
        );
        for rows in [false, true] {
            if rows {
                for id in ["a", "b", "c"] {
                    scope.put_base(&format!("{PIN_ROW}{id}"), ROW.to_string());
                }
            }
            let cx = ExtractContext::new(&scope, 0);
            for (order, untouched) in [
                ([0, 1, 2], &[0, 1, 2][..]),
                ([0, 2, 1], &[0]),
                ([1, 0, 2], &[2]),
                ([1, 2, 0], &[]),
                ([2, 0, 1], &[]),
                ([2, 1, 0], &[]),
            ] {
                let mut values = IndexMap::new();
                for (id, pos) in order.into_iter().zip(assign_positions(&[None; 3])) {
                    values.insert(keys[id].clone(), json!({"g": null, "pos": pos, "u": HOME}));
                }
                defer_ungrouping(&cx, &mut values, &HashSet::new(), &mut HashMap::new());
                for id in 0..3 {
                    let value = &values[&keys[id]];
                    if untouched.contains(&id) {
                        assert_eq!(value, &base[id], "{order:?}");
                    } else {
                        assert!(value["g"].is_null(), "{order:?}");
                    }
                }
                let mut received = [0, 1, 2];
                received.sort_by_key(|&id| (values[&keys[id]]["pos"].as_str().unwrap(), &keys[id]));
                assert_eq!(received, order, "rows={rows}");
            }
        }
    }

    #[test]
    fn a_new_pin_can_go_before_between_or_after_tied_returning_pins() {
        for name in ["Manual", "Handbook"] {
            let mut scope = ScopeState::default();
            let base = json!({"g": "gone", "pos": "V", "u": HOME, "t": "Manual"});
            for id in ["a", "b"] {
                let key = format!("{PIN_TAB}{id}");
                scope.put_base(&key, base.to_string());
                let mut renamed = base.clone();
                renamed["t"] = json!(name);
                scope.put_record(
                    &key,
                    SyncRecord {
                        h: "0000000000003-0000-other".into(),
                        v: renamed,
                        o: ("other".into(), 3),
                    },
                );
            }
            scope.put_record(
                &format!("{PIN_GROUP}gone"),
                SyncRecord {
                    h: "0000000000002-0000-other".into(),
                    v: Value::Null,
                    o: ("other".into(), 2),
                },
            );
            for rows in [false, true] {
                if rows {
                    for id in ["a", "b", "x"] {
                        scope.put_base(&format!("{PIN_ROW}{id}"), ROW.to_string());
                    }
                }
                let cx = ExtractContext::new(&scope, 0);
                for order in [["a", "x", "b"], ["x", "a", "b"], ["a", "b", "x"]] {
                    let keys = order.map(|id| format!("{PIN_TAB}{id}"));
                    let mut values = IndexMap::new();
                    for (key, pos) in keys.iter().zip(assign_positions(&[None; 3])) {
                        values.insert(
                            key.clone(),
                            json!({"g": null, "pos": pos, "u": HOME, "t": "Manual"}),
                        );
                    }
                    let adjusted =
                        defer_ungrouping(&cx, &mut values, &HashSet::new(), &mut HashMap::new());
                    assert_eq!(adjusted.len(), usize::from(order[1] == "x"));
                    for key in adjusted {
                        assert_eq!(values[&key]["t"], name);
                        assert_eq!(values[&key]["g"], "gone");
                    }
                    let mut received = keys.clone();
                    received.sort_by(|a, b| {
                        values[a]["pos"]
                            .as_str()
                            .cmp(&values[b]["pos"].as_str())
                            .then_with(|| state::sync_engine::canon::utf16_order(a, b))
                    });
                    assert_eq!(received, keys, "rows={rows}");
                    let unchanged = ["a", "b"]
                        .into_iter()
                        .filter(|id| values[&format!("{PIN_TAB}{id}")] == base)
                        .count();
                    assert_eq!(unchanged, if order[1] == "x" { 1 } else { 2 });
                }
            }
        }
    }

    #[test]
    fn a_parked_pin_in_a_folder_syncs_its_home_over_a_blank_address() {
        let mut state = BrowserState::from_session(SessionData::fresh(LoadOptions::default()), 0);
        let profile = ProfileId::new("profile");
        for blank in ["", "about:blank"] {
            let parked: ParkedPins = serde_json::from_value(json!({
                "tabs": [{
                    "id": "parked-top-app", "url": blank, "pinnedUrl": HOME,
                    "profileId": profile.as_str(), "pin": { "as": "tile" }, "groupId": "folder",
                }],
                "groups": [{ "id": "folder", "name": "Work" }],
            }))
            .unwrap();
            Arc::make_mut(&mut state.persisted)
                .parked_pins
                .insert(profile.clone(), parked);
            let values = pinned_values(&state, &profile, &|_| None, &HashMap::new(), 0);
            let synced: Vec<&Value> = values
                .iter()
                .filter(|(key, _)| key.ends_with("parked-top-app"))
                .map(|(_, value)| &value["u"])
                .collect();
            assert_eq!(synced, [&json!(HOME)], "{blank:?} synced without its home");
        }
    }
}
