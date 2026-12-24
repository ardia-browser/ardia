use super::*;

#[derive(Default)]
pub(super) struct SharedRemoval {
    pub(super) allow: bool,
    pub(super) keys: HashSet<(ProfileId, String)>,
}

#[derive(Default)]
pub(super) struct SettleOptions {
    pub(super) moved: HashSet<TabId>,
    pub(super) restore: Option<WindowRestore>,
    pub(super) shared: SharedRemoval,
}

impl BrowserState {
    pub fn settled_after(self, prev: &BrowserState, now: Millis, ids: &IdGen) -> BrowserState {
        self.settled_with(
            prev,
            now,
            ids,
            None,
            SettleOptions {
                shared: SharedRemoval {
                    allow: true,
                    keys: HashSet::new(),
                },
                ..SettleOptions::default()
            },
        )
        .0
    }

    pub(crate) fn is_shared_group(&self, group: &TabGroup) -> bool {
        group.pinned
            && group.parent_id.is_none()
            && !self.shared_folders.is_empty()
            && self
                .windows
                .get(&group.window_id)
                .is_some_and(|w| w.kind == WindowKind::Main)
            && self.shared_folders.iter().any(|(profile, key)| {
                *profile == group.profile_id && key.as_str() == group.pin_key()
            })
    }
}

impl Tx<'_> {
    pub(super) fn can_collapse_parent_group(
        &self,
        parent: &TabGroup,
        child: &TabGroup,
        walked: &mut HashSet<GroupId>,
    ) -> bool {
        parent.tab_ids.len() == child.tab_ids.len()
            && !self.s.is_shared_group(parent)
            && walked.insert(parent.id.clone())
    }

    pub(super) fn note_shared_removal(&mut self, action: &Action) {
        match action {
            Action::CloseSyncedTabs { .. }
            | Action::RestoreLayout { .. }
            | Action::Rearrange { .. } => {
                self.shared_removal.allow = true;
            }
            Action::DeleteGroup { group }
            | Action::CloseGroup { group }
            | Action::Ungroup { group }
            | Action::MoveGroupToWindow { group, .. }
            | Action::MoveGroupToProfile { group, .. } => {
                self.note_removed_shared_group(group);
            }
            Action::UpdateGroup { group, patch } if patch.pinned == Some(false) => {
                self.note_removed_shared_group(group);
            }
            Action::MoveGroup {
                group,
                pinned,
                parent,
                ..
            } if !*pinned || parent.is_some() => {
                self.note_removed_shared_group(group);
            }
            _ => {}
        }
    }

    fn note_removed_shared_group(&mut self, group: &GroupId) {
        if let Some(g) = self.s.groups.get(group)
            && self.s.is_shared_group(g)
        {
            self.shared_removal
                .keys
                .insert((g.profile_id.clone(), g.pin_key().to_owned()));
        }
    }

    pub(super) fn keep_emptied_shared_folders(
        &mut self,
        prev: &BrowserState,
        options: &SettleOptions,
    ) {
        let allow_removal = options.shared.allow;
        let removed_keys = &options.shared.keys;
        if allow_removal || prev.shared_folders.is_empty() {
            return;
        }
        let emptied: Vec<Arc<TabGroup>> = prev
            .groups
            .values()
            .filter(|g| {
                prev.is_shared_group(g)
                    && !self.s.groups.contains_key(&g.id)
                    && !removed_keys.contains(&(g.profile_id.clone(), g.pin_key().to_owned()))
                    && self.s.profiles.contains_key(&g.profile_id)
                    && self
                        .s
                        .windows
                        .get(&g.window_id)
                        .is_some_and(|w| w.kind == WindowKind::Main)
                    && !self.s.groups.values().any(|now| {
                        now.window_id == g.window_id
                            && now.profile_id == g.profile_id
                            && now.pinned
                            && now.parent_id.is_none()
                            && now.pin_key() == g.pin_key()
                    })
            })
            .cloned()
            .collect();
        if emptied.is_empty() {
            return;
        }
        let mut next_groups = (*self.s.groups).clone();
        let mut windows = Vec::new();
        for g in emptied {
            let at = prev
                .windows
                .get(&g.window_id)
                .and_then(|pw| {
                    let first = pw.tab_ids.iter().position(|id| g.tab_ids.contains(id))?;
                    let cur_w = self.s.windows.get(&g.window_id)?;
                    pw.tab_ids[..first]
                        .iter()
                        .rev()
                        .filter(|id| !g.tab_ids.contains(*id))
                        .find_map(|id| cur_w.tab_ids.iter().position(|t| t == id))
                        .map(|pos| pos + 1)
                })
                .unwrap_or(0);
            let restored = self.build_empty_folder_group(&g, at);
            next_groups.insert(restored.id.clone(), Arc::new(restored));
            if !windows.contains(&g.window_id) {
                windows.push(g.window_id.clone());
            }
        }
        self.set_groups(next_groups);
        for window in &windows {
            self.reorder_window(window);
        }
    }

    pub(super) fn build_empty_folder_group(&mut self, template: &TabGroup, at: usize) -> TabGroup {
        let tab_id = self.ids.tab();
        let mut tab = Tab::new(
            tab_id.clone(),
            template.window_id.clone(),
            template.profile_id.clone(),
            crate::shared_folders::EMPTY_FOLDER_URL,
            self.now,
        );
        tab.zoom = self.s.settings.page_zoom();
        tab.title = crate::shared_folders::EMPTY_FOLDER_TITLE.into();
        tab.custom_title = Some(crate::shared_folders::EMPTY_FOLDER_TITLE.into());
        tab.page = TabPage::ASLEEP;
        Arc::make_mut(&mut self.s.tabs).insert(tab_id.clone(), Arc::new(tab));
        self.note_tab(&tab_id, Topics::TABS, false);
        let mut restored = template.clone();
        restored.tab_ids = vec![tab_id.clone()];
        restored.shown_tab_ids = None;
        if let Some(w) = self.window_mut(&template.window_id) {
            let pos = at.min(w.tab_ids.len());
            w.tab_ids.insert(pos, tab_id);
        }
        restored
    }
}
