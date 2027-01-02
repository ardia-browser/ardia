use super::MockBrowserEngine;
use crate::types::EngineTabId;
use std::collections::{BTreeMap, BTreeSet, HashSet};

#[derive(Default)]
pub(super) struct SidePanels {
    tab_paths: BTreeMap<(EngineTabId, String), String>,
    off_by_default: BTreeSet<String>,
    on_action_click: HashSet<String>,
    tabs_without: HashSet<EngineTabId>,
}

impl SidePanels {
    pub(super) fn opens_on_action_click(&self, extension_id: &str) -> bool {
        self.on_action_click.contains(extension_id)
    }

    pub(super) fn url(&self, tab: EngineTabId, extension_id: &str) -> Option<String> {
        if extension_id.is_empty() || self.tabs_without.contains(&tab) {
            return None;
        }
        let path = match self.tab_paths.get(&(tab, extension_id.to_owned())) {
            Some(path) => path.as_str(),
            None if self.off_by_default.contains(extension_id) => return None,
            None => "panel.html",
        };
        Some(format!("chrome-extension://{extension_id}/{path}"))
    }
}

impl MockBrowserEngine {
    pub fn set_side_panel_off_by_default(&self, extension_id: &str) {
        self.state
            .lock()
            .side_panels
            .off_by_default
            .insert(extension_id.to_owned());
    }

    pub fn set_tab_side_panel(&self, tab: EngineTabId, extension_id: &str, path: &str) {
        self.state
            .lock()
            .side_panels
            .tab_paths
            .insert((tab, extension_id.to_owned()), path.to_owned());
    }

    pub fn set_side_panel_on_action_click(&self, extension_id: &str, opens: bool) {
        let side_panels = &mut self.state.lock().side_panels;
        if opens {
            side_panels.on_action_click.insert(extension_id.to_owned());
        } else {
            side_panels.on_action_click.remove(extension_id);
        }
    }

    pub fn set_tab_has_side_panels(&self, tab: EngineTabId, has: bool) {
        let side_panels = &mut self.state.lock().side_panels;
        if has {
            side_panels.tabs_without.remove(&tab);
        } else {
            side_panels.tabs_without.insert(tab);
        }
    }
}
