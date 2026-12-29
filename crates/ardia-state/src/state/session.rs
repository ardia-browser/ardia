use super::{
    Arc, BrowserState, BrowserWindow, HashSet, Millis, WRITTEN_SESSION_VERSION, WindowId, WindowKind,
};
use serde::{Serialize, Serializer, ser::SerializeMap};

struct Session<'a>(&'a BrowserState);

struct Sequence<I>(I);

impl<I: Iterator + Clone> Serialize for Sequence<I>
where
    I::Item: Serialize,
{
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(self.0.clone())
    }
}

struct Table<I>(I, bool);

impl<K: Serialize, V: Serialize, I: Iterator<Item = (K, V)> + Clone> Serialize for Table<I> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        if self.1 {
            serializer.collect_map(self.0.clone())
        } else {
            serializer.collect_seq(self.0.clone().map(|(_, row)| row))
        }
    }
}

impl Serialize for Session<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let state = self.0;
        let persisted = &state.persisted;
        let tables = persisted.row_tables;
        let closed = &state.closed;
        let windows = state
            .window_order
            .iter()
            .filter_map(|id| state.windows.get(id))
            .filter(|w| w.kind.is_saved());
        let saved: HashSet<_> = windows.clone().map(|w| &w.id).collect();
        let mut out = serializer.serialize_map(None)?;
        macro_rules! fields {
            ($($name:literal => $value:expr),+ $(,)?) => {{
                $(out.serialize_entry($name, &$value)?;)+
                for (key, value) in &persisted.extra {
                    if !matches!(key.as_str(), $($name)|+) {
                        out.serialize_entry(key, value)?;
                    }
                }
            }};
        }
        fields! {
            "profiles" => Table(state.profiles.iter().filter(|(id, _)| !id.is_incognito()), true),
            "profileOrder" => Sequence(state.profile_order.iter().filter(|id| !id.is_incognito())),
            "orphanedProfileData" => persisted.orphaned_profile_data,
            "settings" => state.settings,
            "settingsMeta" => state.settings_meta,
            "windows" => Table(windows.clone().map(|w| (&w.id, w)), tables),
            "windowOrder" => Sequence(windows.map(|w| &w.id)),
            "focusedWindowId" => state.focus_order.iter().find(|id| saved.contains(id)),
            "lastProfileId" => state.last_profile_id,
            "tabs" => Table(state.tabs.values().filter(|t| saved.contains(&t.window_id) && !t.profile_id.is_incognito() && !t.live.peek).map(|t| (&t.id, t.saved())), tables),
            "groups" => Table(state.groups.values().filter(|g| saved.contains(&g.window_id)).map(|g| (&g.id, g)), tables),
            "splits" => Table(state.splits.values().filter(|v| saved.contains(&v.window_id)).map(|v| (&v.id, v)), tables),
            "closedTabs" => Sequence(closed.tabs.iter().filter(|c| !c.tab.profile_id.is_incognito())),
            "closedWindows" => Sequence(closed.windows.iter().filter(|c| c.tabs.iter().all(|t| !t.snapshot.profile_id.is_incognito()))),
            "parkedPins" => Table(persisted.parked_pins.iter().filter(|(id, _)| !id.is_incognito()), true),
            "pinChoices" => persisted.pin_choices,
            "pinSync" => persisted.pin_sync,
            "topAppsMerged" => persisted.top_apps_merged,
            "closedGroups" => Sequence(closed.groups.iter().filter(|c| c.tabs.iter().all(|t| !t.profile_id.is_incognito()))),
            "deletedGroups" => Sequence(closed.deleted_groups.iter().filter(|c| c.tabs.iter().all(|t| !t.profile_id.is_incognito()))),
            "cleanedTabs" => Sequence(closed.cleaned_tabs.iter().filter(|c| !c.tab.profile_id.is_incognito())),
            "version" => WRITTEN_SESSION_VERSION,
        }
        if !persisted.data_to_delete.is_empty() {
            out.serialize_entry("profileDataToDelete", &persisted.data_to_delete)?;
        }
        if !closed.left_histories.is_empty() {
            out.serialize_entry("leftHistories", &closed.left_histories.as_slice())?;
        }
        out.end()
    }
}

const SESSION_BUDGET_BYTES: usize = crate::persistence::Limits::SESSION.max_bytes
    - r#"{"backupAt":-9223372036854775808,"session":}"#.len();

impl BrowserState {
    pub fn session_json(&self) -> String {
        let json = serde_json::to_string(&Session(self)).unwrap_or_else(|_| "{}".to_owned());
        if json.len() <= SESSION_BUDGET_BYTES {
            return json;
        }
        drop(json);
        crate::tabs::pins::without_pinned_favicons(|| {
            serde_json::to_string(&Session(self)).unwrap_or_else(|_| "{}".to_owned())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::super::*;

    #[test]
    fn streamed_session_matches_saved_rows_and_preserves_unknown_fields() {
        let mut state = BrowserState::default();
        let window = WindowId::new("window");
        let profile = ProfileId::new("profile");
        Arc::make_mut(&mut state.windows).insert(
            window.clone(),
            Arc::new(BrowserWindow::new(
                window.clone(),
                WindowKind::Main,
                profile.clone(),
                0,
            )),
        );
        Arc::make_mut(&mut state.window_order).push(window.clone());
        for peek in [false, true] {
            let id = TabId::new(if peek { "peek" } else { "tab" });
            let mut tab = Tab::new(
                id.clone(),
                window.clone(),
                profile.clone(),
                "https://example.org/",
                0,
            );
            tab.live.peek = peek;
            Arc::make_mut(&mut state.tabs).insert(id, Arc::new(tab));
        }
        for tables in [true, false] {
            let persisted = Arc::make_mut(&mut state.persisted);
            persisted.row_tables = tables;
            persisted.extra.insert("version".into(), Value::Null);
            persisted.extra.insert("unknown".into(), Value::Bool(true));
            let saved: Value = serde_json::from_str(&state.session_json()).unwrap();
            assert_eq!(saved, state.to_session_value());
        }
    }
}

impl BrowserState {
    pub(super) fn closed_for_launch(mut self, now: Millis) -> BrowserState {
        let ids = crate::ids::IdGen::with_launch(crate::ids::to_base36(now.max(0) as u64));
        let windows: Vec<WindowId> = self.window_order.iter().cloned().collect();
        let main_windows: Vec<Arc<BrowserWindow>> = windows
            .iter()
            .filter_map(|id| self.windows.get(id))
            .filter(|w| w.kind == WindowKind::Main)
            .cloned()
            .collect();
        let mut tx = crate::actions::Tx::new(&mut self, now, &ids);
        for w in &main_windows {
            tx.park_pins_for_launch(w);
        }
        for w in windows {
            tx.close_window(&w, false);
        }
        for park in Arc::make_mut(&mut self.persisted).parked_pins.values_mut() {
            for group in &mut park.groups {
                group.collapsed = true;
            }
        }
        Arc::make_mut(&mut self.closed).forget_launch_hints();
        self
    }
}
