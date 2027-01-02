use state::{TabId, WindowId};

use super::SidePanelEntry;
use crate::coordinator::{AppCoordinator, Bridge};

impl SidePanelEntry {
    pub(super) fn close_on(&mut self, tab: TabId) {
        self.shown_tabs.remove(&tab);
        self.pages_before_reopen.remove(&tab);
        self.closed_tabs.insert(tab);
    }

    pub(super) fn close_requested(
        &mut self,
        extension_id: &str,
        tab: &TabId,
        active: Option<&TabId>,
        shown: Option<&TabId>,
    ) -> bool {
        if self.extension_id != extension_id {
            return false;
        }
        let shuts = active == Some(tab) || shown == Some(tab);
        if !shuts {
            self.close_on(tab.clone());
        }
        shuts
    }
}

impl Bridge {
    pub(super) fn take_side_panel(&mut self, window: &WindowId) -> Option<SidePanelEntry> {
        let entry = self.side_panels.remove(window)?;
        self.shut_side_panels.insert(
            window.clone(),
            SidePanelEntry {
                profile: entry.profile.clone(),
                extension_id: entry.extension_id.clone(),
                hidden: true,
                closed_tabs: entry.closed_tabs.clone(),
                closed_pages: entry.closed_pages.clone(),
                ..SidePanelEntry::default()
            },
        );
        Some(entry)
    }
}

impl AppCoordinator {
    pub(super) fn recall_closed_side_panels(&self, window: &WindowId, extension_id: &str) {
        let Some((profile, _)) = self.extension_profile(window) else {
            return;
        };
        let mut bridge = self.bridge.lock();
        if let Some(entry) = bridge.shut_side_panels.remove(window)
            && entry.extension_id == extension_id
            && entry.profile == profile
        {
            bridge.side_panels.entry(window.clone()).or_insert(entry);
        }
    }

    pub(crate) fn close_side_panel_on_tab(&self, window: &WindowId) {
        let shown = {
            let bridge = self.bridge.lock();
            bridge
                .side_panels
                .get(window)
                .filter(|entry| !entry.hidden)
                .and_then(|entry| entry.tab.clone())
        };
        self.close_side_panel_on(window, shown.or_else(|| self.shown_tab(window)));
    }

    pub(super) fn close_side_panel_on(&self, window: &WindowId, tab: Option<TabId>) {
        let tab = tab.or_else(|| {
            self.bridge
                .lock()
                .side_panels
                .get(window)
                .and_then(|entry| entry.tab.clone())
        });
        let per_tab = tab
            .as_ref()
            .is_some_and(|tab| self.panel_turned_on_per_tab(window, tab));
        let others = {
            let state = self.store.snapshot();
            let mut bridge = self.bridge.lock();
            let Some(entry) = bridge.side_panels.get_mut(window) else {
                return;
            };
            let Some(tab) = tab else {
                drop(bridge);
                self.shut_side_panel(window);
                return;
            };
            let live = |id: &TabId| {
                state
                    .tab(id.as_str())
                    .is_some_and(|t| &t.window_id == window)
            };
            if !per_tab
                && let Some(card) = entry.cards.iter().find(|card| card.owners.contains(&tab))
            {
                entry
                    .closed_pages
                    .entry(card.url.clone())
                    .or_default()
                    .insert(tab.clone());
                entry.shown_tabs.retain(|id| !card.owners.contains(id));
            }
            entry.close_on(tab);
            entry.shown_tabs.iter().any(live)
        };
        if others {
            self.hide_side_panel(window);
        } else {
            self.shut_side_panel(window);
        }
    }

    pub(super) fn renew_side_panel_if_closed(&self, window: &WindowId, tab: &TabId) {
        let Some(extension_id) = self
            .bridge
            .lock()
            .side_panels
            .get(window)
            .map(|entry| entry.extension_id.clone())
        else {
            return;
        };
        let url = self
            .engine_tab(tab)
            .zip(self.engine())
            .and_then(|(engine_tab, engine)| engine.side_panel_url(engine_tab, &extension_id).ok())
            .flatten();
        if let Some(entry) = self.bridge.lock().side_panels.get_mut(window)
            && (entry.closed_tabs.contains(tab)
                || url.is_some_and(|url| entry.closed_pages.contains_key(&url)))
        {
            let pages = entry.cards.iter().map(|card| card.engine_tab).collect();
            entry.pages_before_reopen.insert(tab.clone(), pages);
        }
    }

    fn panel_turned_on_per_tab(&self, window: &WindowId, closing: &TabId) -> bool {
        let Some(extension_id) = self
            .bridge
            .lock()
            .side_panels
            .get(window)
            .map(|entry| entry.extension_id.clone())
        else {
            return false;
        };
        let Some(engine) = self.engine() else {
            return false;
        };
        let profile = self.engine_profile_of(closing);
        let state = self.shown_state();
        state
            .tabs
            .values()
            .filter(|tab| &tab.window_id == window && &tab.id != closing)
            .filter(|tab| self.engine_profile_of(&tab.id) == profile)
            .filter_map(|tab| self.engine_tab(&tab.id))
            .any(
                |engine_tab| match engine.side_panel_url(engine_tab, &extension_id) {
                    Ok(url) => url.is_none_or(|url| !url.starts_with("chrome-extension://")),
                    Err(_) => false,
                },
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_requested_close_never_reaches_past_the_tab_it_names_unless_that_tab_is_on_screen() {
        let tabs = ["a", "b", "c"].map(TabId::new);
        let on_screen = || std::iter::once(None).chain(tabs.iter().map(Some));
        let some_of = |mask: usize| {
            let picked = tabs.iter().enumerate();
            picked
                .filter(move |(at, _)| mask & (1 << at) != 0)
                .map(|(_, tab)| tab.clone())
        };
        let mut states = 0;
        for closed in 0..1 << tabs.len() {
            let open = !closed;
            let before = SidePanelEntry {
                extension_id: "alpha".into(),
                tab: Some(tabs[0].clone()),
                shown_tabs: some_of(open).collect(),
                closed_tabs: some_of(closed).collect(),
                pages_before_reopen: some_of(closed).map(|tab| (tab, Vec::new())).collect(),
                synced_for: Some(tabs[0].clone()),
                opened: 7,
                ..SidePanelEntry::default()
            };
            for tab in &tabs {
                for active in on_screen() {
                    for shown in on_screen() {
                        for extension in ["alpha", "beta"] {
                            states += 1;
                            let at = format!(
                                "{extension} closes {tab}, active {active:?}, shown {shown:?}, closed {closed:03b}"
                            );
                            let mut after = before.clone();
                            let shuts = after.close_requested(extension, tab, active, shown);
                            let named = active == Some(tab) || shown == Some(tab);
                            assert_eq!(shuts, extension == "alpha" && named, "{at}");
                            if shuts || extension == "beta" {
                                assert_eq!(after, before, "{at}");
                                continue;
                            }
                            let mut expected = before.clone();
                            expected.shown_tabs.remove(tab);
                            expected.closed_tabs.insert(tab.clone());
                            expected.pages_before_reopen.remove(tab);
                            assert_eq!(after, expected, "{at}");
                        }
                    }
                }
            }
        }
        assert_eq!(states, 8 * 3 * 4 * 4 * 2);
    }

    #[test]
    fn a_shut_panel_opens_again_for_the_clicked_tab_and_the_one_on_screen() {
        let _scope = crate::control_scope::ControlScope::isolated();
        let world = crate::tab_lifecycle::tests::World::new(1);
        let app = &world.app;
        let window = app.store().snapshot().window_order[0].clone();
        let (front, back) = (world.front.clone(), world.hidden[0].clone());
        for (tab, path) in [(&front, "front.html"), (&back, "back.html")] {
            let page = app.engine_tab(tab).expect("a live page");
            world.engine.set_tab_side_panel(page, "alpha", path);
        }
        let flip = || app.flip_side_panel_on(&window, Some(back.clone()), "alpha");
        let hidden_on = |tab: &TabId| {
            app.sync_side_panel_on(&window, Some(tab.clone()));
            let bridge = app.bridge.lock();
            bridge.side_panels.get(&window).map(|entry| entry.hidden)
        };
        flip();
        assert_eq!(hidden_on(&front), Some(false));

        flip();
        assert_eq!(hidden_on(&front), None, "closing both shuts the panel");
        assert_eq!(hidden_on(&back), None);

        flip();
        assert_eq!(hidden_on(&back), Some(false));
        assert_eq!(hidden_on(&front), Some(false), "one click opens both");
    }

    #[test]
    fn tabs_closed_in_a_shut_panel_are_forgotten_with_their_extension_or_window() {
        let _scope = crate::control_scope::ControlScope::isolated();
        let world = crate::tab_lifecycle::tests::World::new(0);
        let app = &world.app;
        let window = app.store().snapshot().window_order[0].clone();
        let front = world.front.clone();
        let (profile, _) = app.extension_profile(&window).expect("a profile");
        let kept = || app.bridge.lock().shut_side_panels.contains_key(&window);
        let close = || {
            app.open_side_panel(&window, Some(front.clone()), "alpha");
            assert!(!kept(), "an open panel has its own closed tabs");
            app.close_side_panel_on(&window, Some(front.clone()));
            assert!(kept());
        };
        close();
        app.close_extension_views(&profile, "beta");
        assert!(kept(), "another extension going away changes nothing");
        app.close_extension_views(&profile, "alpha");
        assert!(!kept());
        close();
        app.forget_closed_window(&window);
        assert!(!kept());
    }
}
