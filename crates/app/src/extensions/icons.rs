use std::collections::{HashMap, HashSet};
use std::sync::{Arc, OnceLock};

use engine::ExtensionActionStates;
use serde_json::Value;
use state::TabId;
use ui::host_data::ExtensionItem;
use ui::primitives::favicon::{PreparedImage, prepared_data_uri};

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

#[derive(Default)]
pub(crate) struct TabActions {
    states: ExtensionActionStates,
    prepared: HashMap<String, PreparedImage<Arc<gpui::Image>>>,
    decoded: OnceLock<HashMap<String, Arc<gpui::Image>>>,
}

impl TabActions {
    fn new(states: ExtensionActionStates) -> Self {
        let prepared = states
            .iter()
            .filter_map(|(id, state)| {
                let uri = state
                    .icon
                    .as_deref()
                    .filter(|uri| uri.starts_with("data:"))?;
                Some((id.clone(), prepared_data_uri(uri)))
            })
            .collect();
        Self {
            states,
            prepared,
            decoded: OnceLock::new(),
        }
    }

    fn publish(
        self: &Arc<Self>,
        current: Option<&Arc<Self>>,
        images: HashMap<String, Arc<gpui::Image>>,
    ) -> bool {
        current.is_some_and(|active| Arc::ptr_eq(active, self)) && self.decoded.set(images).is_ok()
    }

    pub(super) fn merge(
        &self,
        items: &[ExtensionItem],
        previous: &[ExtensionItem],
    ) -> Vec<ExtensionItem> {
        merge_actions(items, &self.states, |id, _| {
            match self.prepared.get(id)? {
                PreparedImage::Ready(image) => Some(image.clone()),
                PreparedImage::Unreadable => None,
                PreparedImage::Pending => match self.decoded.get() {
                    Some(images) => images.get(id).cloned(),
                    None => previous.iter().find(|item| item.id == id)?.icon.clone(),
                },
            }
        })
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
        telemetry::counts::count("extension_action_state_requests");
        let states = engine
            .extension_action_states(engine_tab, &ids)
            .unwrap_or_else(|problem| {
                telemetry::counts::count("extension_action_state_failures");
                log::debug!("{tab} has no extension action states: {problem}");
                ExtensionActionStates::new()
            });
        let actions = Arc::new(TabActions::new(states));
        self.bridge.lock().runtime_mut(tab).action_states = Some(actions.clone());
        self.prepare_action_icons(tab, &actions);
        actions
    }

    fn prepare_action_icons(&self, tab: &TabId, actions: &Arc<TabActions>) {
        if !actions
            .prepared
            .values()
            .any(|image| matches!(image, PreparedImage::Pending))
        {
            return;
        }
        let pending = Arc::downgrade(actions);
        let icons = crate::counted::prepare_in_background(
            self.background_executor.get(),
            "ardia-action-icons",
            move || {
                let Some(actions) = pending.upgrade() else {
                    return HashMap::new();
                };
                actions
                    .prepared
                    .iter()
                    .filter(|(_, image)| matches!(image, PreparedImage::Pending))
                    .filter_map(|(id, _)| {
                        let uri = actions.states.get(id)?.icon.as_deref()?;
                        Some((id.clone(), image_of(uri)?))
                    })
                    .collect()
            },
        );
        let me = self.weak();
        let tab = tab.clone();
        let current = Arc::downgrade(actions);
        self.spawn(async move {
            let images = icons.await.unwrap_or_default();
            let Some(actions) = current.upgrade() else {
                return;
            };
            let Some(me) = me.upgrade() else { return };
            let changed = actions.publish(
                me.bridge.lock().runtime(&tab).action_states.as_ref(),
                images,
            );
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
        state.prepared.insert("a".into(), PreparedImage::Pending);
        let current = Arc::new(state);
        let other = Arc::new(TabActions::default());
        let images = HashMap::from([("a".to_owned(), image_of(DOT).unwrap())]);
        assert!(!current.publish(None, images.clone()));
        assert!(!current.publish(Some(&other), images.clone()));
        assert!(current.merge(&items, &[])[0].icon.is_none());
        assert!(current.publish(Some(&current), images));
        assert!(!current.publish(Some(&current), HashMap::new()));
        assert!(current.merge(&items, &[])[0].icon.is_some());
        assert!(other.merge(&items, &[])[0].icon.is_none());
    }

    #[test]
    fn only_a_pending_icon_may_reuse_the_previous_image_until_publication() {
        let packaged = image_of(&dot("010203")).unwrap();
        let old = image_of(&dot("040506")).unwrap();
        let new = image_of(&dot("070809")).unwrap();
        let item = |icon: &Arc<gpui::Image>| ExtensionItem {
            id: "action".into(),
            icon: Some(icon.clone()),
            ..Default::default()
        };
        let items = [item(&packaged)];
        for cached in [false, true] {
            for readable in [false, true] {
                for previous in [vec![], vec![item(&old)]] {
                    let mut actions = TabActions::default();
                    actions.states.entry("action".into()).or_default().icon = Some(DOT.into());
                    let result = readable.then(|| new.clone());
                    let prepared = if cached {
                        PreparedImage::known(result.clone())
                    } else {
                        PreparedImage::Pending
                    };
                    actions.prepared.insert("action".into(), prepared);
                    let actions = Arc::new(actions);
                    let shown = || actions.merge(&items, &previous)[0].icon.clone().unwrap();
                    let final_icon = result.as_ref().unwrap_or(&packaged);
                    let expected = if cached {
                        final_icon
                    } else if previous.is_empty() {
                        &packaged
                    } else {
                        &old
                    };
                    assert!(Arc::ptr_eq(&shown(), expected));
                    let images = result
                        .clone()
                        .map(|icon| ("action".into(), icon))
                        .into_iter()
                        .collect();
                    assert!(actions.publish(Some(&actions), images));
                    assert!(Arc::ptr_eq(&shown(), final_icon));
                }
            }
        }
    }

    fn dot(colour: &str) -> String {
        format!(
            "data:image/svg+xml,<svg xmlns='http://www.w3.org/2000/svg' width='8' height='8'><rect width='8' height='8' fill='%23{colour}'/></svg>"
        )
    }

    fn hold_publications(app: &AppCoordinator) -> impl Fn() -> Vec<crate::coordinator::LocalTask> {
        let waiting = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let queue = waiting.clone();
        app.attach_spawner(move |task| queue.borrow_mut().push(task));
        waiting.take();
        move || waiting.take()
    }

    #[test]
    fn one_extension_changing_its_icon_never_shows_a_packaged_icon_in_between() {
        let _scope = crate::control_scope::ControlScope::isolated();
        let world = crate::tab_lifecycle::tests::World::new(1);
        let app = &world.app;
        let publications = hold_publications(app);
        let window = app.focused_window().expect("a window");
        let (profile, _) = app.extension_profile(&window).expect("a profile");
        let packaged = image_of(&dot("111111")).expect("a packaged icon");
        let item = |id: &str| ExtensionItem {
            id: id.into(),
            icon: Some(packaged.clone()),
            enabled: true,
            has_action: true,
            ..Default::default()
        };
        let items = vec![(item("quiet"), false), (item("busy"), false)];
        app.bridge.lock().extension_lists.insert(profile, items);
        world.engine.set_extension_icon("quiet", &dot("00aa00"));
        world.engine.set_extension_icon("busy", &dot("aa0000"));
        let shown = || {
            let list = app.extension_list(&window);
            let icon = |id: &str| {
                let item = list.items.iter().find(|item| item.id == id).unwrap();
                item.icon.as_ref().unwrap().id
            };
            (icon("quiet"), icon("busy"))
        };
        let publish = || {
            let tasks = publications();
            assert_eq!(tasks.len(), 1);
            for task in tasks {
                block_on(task);
            }
            world.pump();
        };
        app.rebuild_snapshot(&window);
        publish();
        let (quiet, mut busy) = shown();
        assert_ne!(quiet, packaged.id);
        assert_ne!(busy, packaged.id);
        let mut now = std::time::Instant::now();
        for colour in ["0000aa", "aa00aa", "00aaaa"] {
            world.engine.set_extension_icon("busy", &dot(colour));
            now += std::time::Duration::from_secs(1);
            app.extension_actions_changed_at(now);
            world.pump();
            assert_eq!(shown(), (quiet, busy), "the row blinked before publication");
            publish();
            let next = shown();
            assert_eq!(next.0, quiet);
            assert_ne!(next.1, busy);
            assert_ne!(next.1, packaged.id);
            busy = next.1;
        }
        let known = app.extension_list(&window);
        app.extension_actions_changed_at(now + std::time::Duration::from_secs(1));
        world.pump();
        assert!(publications().is_empty());
        assert_eq!(app.extension_list(&window), known);
    }

    #[test]
    fn pending_icons_only_borrow_from_the_same_tab_and_profile() {
        let _scope = crate::control_scope::ControlScope::isolated();
        let world = crate::tab_lifecycle::tests::World::new(1);
        let app = &world.app;
        let publications = hold_publications(app);
        let window = app.focused_window().unwrap();
        let (profile, _) = app.extension_profile(&window).unwrap();
        let item = ExtensionItem {
            id: "action".into(),
            enabled: true,
            has_action: true,
            ..Default::default()
        };
        app.bridge
            .lock()
            .extension_lists
            .insert(profile.clone(), vec![(item.clone(), false)]);
        world.engine.set_extension_icon("action", &dot("73ace0"));
        let previous = ExtensionItem {
            icon: image_of(&dot("012345")),
            ..item
        };
        assert!(previous.icon.is_some());
        for tab in [&world.front, &world.hidden[0]] {
            for source in [&profile, &state::ProfileId::new("other")] {
                let list = ui::host_data::ExtensionList {
                    profile: Some(source.clone()),
                    loaded: true,
                    items: Arc::new(vec![previous.clone()]),
                };
                app.bridge
                    .lock()
                    .toolbar_snapshots
                    .insert(window.clone(), (Some(tab.clone()), list));
                let next = app.build_extension_list(&window, Some(&world.front));
                assert_eq!(
                    next.items[0].icon.is_some(),
                    tab == &world.front && source == &profile
                );
            }
        }
        for task in publications() {
            block_on(task);
        }
    }

    #[test]
    fn another_tab_shows_icons_prepared_for_the_first_at_once() {
        let _scope = crate::control_scope::ControlScope::isolated();
        let world = crate::tab_lifecycle::tests::World::new(1);
        let app = &world.app;
        let publications = hold_publications(app);
        world.engine.set_extension_icon("a", &dot("ab12ef"));
        let items = [ExtensionItem {
            id: "a".into(),
            enabled: true,
            has_action: true,
            ..Default::default()
        }];
        let shown = |tab: &TabId| {
            let merged = app.tab_action_states(tab, &items).merge(&items, &[]);
            merged[0].icon.clone()
        };
        assert!(shown(&world.front).is_none());
        for task in publications() {
            block_on(task);
        }
        let first = shown(&world.front).unwrap();
        let second = shown(&world.hidden[0]).expect("another tab reused the prepared icon");
        assert!(Arc::ptr_eq(&first, &second));
        assert!(publications().is_empty());
    }
}
