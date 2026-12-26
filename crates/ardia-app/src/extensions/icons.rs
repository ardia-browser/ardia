use std::collections::{HashMap, HashSet};
use std::sync::{Arc, OnceLock};

use ardia_engine::ExtensionActionStates;
use ardia_state::TabId;
use ardia_ui::host_data::ExtensionItem;
use serde_json::Value;

use super::{AppCoordinator, flag, image_of, merge_actions, parse_list, text};

pub(super) fn rows(reply: &Value) -> &[Value] {
    reply
        .get("extensions")
        .unwrap_or(reply)
        .as_array()
        .map_or(&[], Vec::as_slice)
}

pub(super) fn ids_with_flag(reply: &Value, key: &str) -> HashSet<String> {
    rows(reply)
        .iter()
        .filter(|row| flag(row, key))
        .map(|row| text(row, "id"))
        .filter(|id| !id.is_empty())
        .collect()
}

pub(super) async fn parse(
    executor: Option<&gpui::BackgroundExecutor>,
    value: &Value,
) -> Vec<ExtensionItem> {
    if rows(value).iter().any(|row| {
        ["actionIcon", "icon"].iter().any(|key| {
            row.get(*key)
                .and_then(Value::as_str)
                .is_some_and(|uri| uri.starts_with("data:"))
        })
    }) {
        let reply = value.clone();
        if let Ok(items) =
            crate::counted::prepare_in_background(executor, "ardia-extension-list", move || {
                parse_list(&reply, false)
            })
            .await
        {
            return items;
        }
    }
    super::parse_rows(value, false, |_| None)
}

pub(crate) type ShownActionIcons = Arc<HashMap<String, (String, Arc<gpui::Image>)>>;

#[derive(Default)]
pub(crate) struct TabActions {
    states: ExtensionActionStates,
    icons: OnceLock<HashMap<String, Arc<gpui::Image>>>,
    shown: HashMap<String, Arc<gpui::Image>>,
}

impl TabActions {
    fn publish(
        self: &Arc<Self>,
        current: Option<&Arc<Self>>,
        images: HashMap<String, Arc<gpui::Image>>,
    ) -> bool {
        current.is_some_and(|active| Arc::ptr_eq(active, self)) && self.icons.set(images).is_ok()
    }

    pub(super) fn merge(&self, items: &[ExtensionItem]) -> Vec<ExtensionItem> {
        merge_actions(items, &self.states, |id, _| match self.icons.get() {
            Some(icons) => icons.get(id).cloned(),
            None => self.shown.get(id).cloned(),
        })
    }

    fn data_icons(&self) -> impl Iterator<Item = (&String, &str)> {
        self.states.iter().filter_map(|(id, state)| {
            let uri = state.icon.as_deref()?;
            uri.starts_with("data:").then_some((id, uri))
        })
    }

    fn reuse(states: ExtensionActionStates, shown: &ShownActionIcons) -> Self {
        let mut actions = Self {
            states,
            ..Self::default()
        };
        let mut wanted = 0;
        let mut known = HashMap::new();
        let mut last = HashMap::new();
        for (id, uri) in actions.data_icons() {
            wanted += 1;
            if let Some((seen, image)) = shown.get(id) {
                let into = if seen == uri { &mut known } else { &mut last };
                into.insert(id.clone(), image.clone());
            }
        }
        if known.len() == wanted {
            let _ = actions.icons.set(known);
        } else {
            last.extend(known);
            actions.shown = last;
        }
        actions
    }

    fn still_shown(&self, shown: &ShownActionIcons) -> ShownActionIcons {
        if self.icons.get().is_some() {
            return self.shown_icons();
        }
        Arc::new(
            self.data_icons()
                .filter_map(|(id, _)| Some((id.clone(), shown.get(id)?.clone())))
                .collect(),
        )
    }

    fn shown_icons(&self) -> ShownActionIcons {
        let icons = self.icons.get();
        Arc::new(
            self.data_icons()
                .filter_map(|(id, uri)| {
                    let image = icons?.get(id)?.clone();
                    Some((id.clone(), (uri.to_owned(), image)))
                })
                .collect(),
        )
    }
}

impl AppCoordinator {
    pub(super) fn tab_action_states(
        &self,
        tab: &TabId,
        items: &[ExtensionItem],
    ) -> Arc<TabActions> {
        if let Some(known) = self.bridge.lock().runtime(tab).action_states.as_ref() {
            return known.clone();
        }
        let ids: Vec<String> = items
            .iter()
            .filter(|item| item.enabled && item.has_action)
            .map(|item| item.id.clone())
            .collect();
        let (Some(engine_tab), Some(engine)) = (self.engine_tab(tab), self.engine()) else {
            return Arc::default();
        };
        if ids.is_empty() {
            return Arc::default();
        }
        ardia_telemetry::counts::count("extension_action_state_requests");
        let states = engine
            .extension_action_states(engine_tab, &ids)
            .unwrap_or_else(|problem| {
                ardia_telemetry::counts::count("extension_action_state_failures");
                log::debug!("{tab} has no extension action states: {problem}");
                ExtensionActionStates::new()
            });
        let mut bridge = self.bridge.lock();
        let runtime = bridge.runtime_mut(tab);
        let actions = Arc::new(TabActions::reuse(states, &runtime.shown_action_icons));
        runtime.shown_action_icons = actions.still_shown(&runtime.shown_action_icons);
        runtime.action_states = Some(actions.clone());
        drop(bridge);
        self.prepare_action_icons(tab, &actions);
        actions
    }

    fn prepare_action_icons(&self, tab: &TabId, actions: &Arc<TabActions>) {
        if actions.icons.get().is_some() || actions.data_icons().next().is_none() {
            return;
        }
        let pending = Arc::downgrade(actions);
        let icons = crate::counted::prepare_in_background(
            self.background_executor.get(),
            "ardia-action-icons",
            move || {
                let actions = pending.upgrade()?;
                let images = actions
                    .states
                    .iter()
                    .filter_map(|(id, state)| Some((id.clone(), image_of(state.icon.as_deref()?)?)))
                    .collect();
                Some((actions, images))
            },
        );
        let me = self.weak();
        let tab = tab.clone();
        self.spawn(async move {
            let Ok(Some((actions, images))) = icons.await else {
                return;
            };
            let Some(me) = me.upgrade() else { return };
            let changed = {
                let mut bridge = me.bridge.lock();
                let changed = actions.publish(bridge.runtime(&tab).action_states.as_ref(), images);
                if changed {
                    bridge.runtime_mut(&tab).shown_action_icons = actions.shown_icons();
                }
                changed
            };
            if changed {
                me.refresh_snapshots();
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures::executor::block_on;
    use serde_json::json;

    const DOT: &str = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";

    #[test]
    fn list_icons_are_prepared_off_thread_with_the_manifest_fallback() {
        let worker = crate::counted::prepare_in_background(None, "test-extension-icons", || {
            std::thread::current().id()
        });
        assert_ne!(block_on(worker).unwrap(), std::thread::current().id());
        let rows = json!([
            {"id":"a","icon":DOT,"actionIcon":"data:invalid","incognito":true},
            {"id":"b","actionIcon":DOT,"enabled":true},
            {"enabled":true}
        ]);
        for value in [&rows, &json!({"extensions":rows})] {
            let parsed = block_on(parse(None, value));
            assert_eq!(parsed.len(), 2);
            assert!(parsed.iter().all(|item| item.icon.is_some()));
            assert_eq!(
                ids_with_flag(value, "incognito"),
                HashSet::from(["a".into()])
            );
            assert_eq!(ids_with_flag(value, "enabled"), HashSet::from(["b".into()]));
        }
    }

    #[test]
    fn only_the_current_tab_snapshot_can_publish_its_action_icons_once() {
        let item = ExtensionItem {
            id: "a".into(),
            ..Default::default()
        };
        let items = [item];
        let mut state = TabActions::default();
        state.states.entry("a".into()).or_default().icon = Some(DOT.into());
        let current = Arc::new(state);
        let other = Arc::new(TabActions::default());
        let images = HashMap::from([("a".to_owned(), image_of(DOT).unwrap())]);
        assert!(!current.publish(None, images.clone()));
        assert!(!current.publish(Some(&other), images.clone()));
        assert!(current.merge(&items)[0].icon.is_none());
        assert!(current.publish(Some(&current), images));
        assert!(!current.publish(Some(&current), HashMap::new()));
        assert!(current.merge(&items)[0].icon.is_some());
        assert!(other.merge(&items)[0].icon.is_none());
    }

    #[test]
    fn a_refreshed_action_keeps_showing_its_last_icon_instead_of_the_manifest_one() {
        const OTHER: &str = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==";
        let manifest = Arc::new(gpui::Image::from_bytes(gpui::ImageFormat::Png, vec![0]));
        let items = [ExtensionItem {
            id: "a".into(),
            icon: Some(manifest.clone()),
            ..Default::default()
        }];
        let states_with = |uri: &str| {
            let mut states = ExtensionActionStates::new();
            states.entry("a".into()).or_default().icon = Some(uri.into());
            states
        };
        let first = Arc::new(TabActions::reuse(states_with(DOT), &Arc::default()));
        let decoded = image_of(DOT).unwrap();
        assert!(first.publish(
            Some(&first),
            HashMap::from([("a".to_owned(), decoded.clone())])
        ));
        let shown = first.shown_icons();
        let icon_of = |actions: &TabActions| actions.merge(&items)[0].icon.clone().unwrap();

        let same = TabActions::reuse(states_with(DOT), &shown);
        assert!(same.icons.get().is_some());
        assert!(Arc::ptr_eq(&icon_of(&same), &decoded));

        let changed = Arc::new(TabActions::reuse(states_with(OTHER), &shown));
        assert!(changed.icons.get().is_none());
        assert!(Arc::ptr_eq(&icon_of(&changed), &decoded));
        let next = image_of(OTHER).unwrap();
        assert!(changed.publish(
            Some(&changed),
            HashMap::from([("a".to_owned(), next.clone())])
        ));
        assert!(Arc::ptr_eq(&icon_of(&changed), &next));
        assert!(!Arc::ptr_eq(&icon_of(&changed), &manifest));

        let cleared = TabActions::reuse(ExtensionActionStates::new(), &shown);
        let remembered = cleared.still_shown(&shown);
        assert!(remembered.is_empty());
        let again = TabActions::reuse(states_with(OTHER), &remembered);
        assert!(Arc::ptr_eq(&icon_of(&again), &manifest));

        let pending = TabActions::reuse(states_with(OTHER), &shown);
        assert!(Arc::ptr_eq(&pending.still_shown(&shown)["a"].1, &decoded));
    }
}
