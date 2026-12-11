use super::*;
use crate::model::TileFolder;
use crate::saved_layout::{
    LayoutPin, LayoutSlot, MAX_LAYOUT_GROUPS, MAX_LAYOUT_TABS, RestoredLayout, SavedLayout,
};
use crate::splits::SplitSlot;

struct Checked {
    profiles: Vec<ProfileId>,
    roots: Vec<usize>,
}

fn root_of(layout: &SavedLayout, group: usize) -> Result<usize, ActionError> {
    let mut at = group;
    for _ in 0..=groups::MAX_GROUP_DEPTH {
        match layout.groups[at].parent {
            Some(parent) => at = parent,
            None => return Ok(at),
        }
    }
    Err(ActionError::Invalid(
        "the layout's groups nest in a loop or too deep",
    ))
}

impl Tx<'_> {
    pub(super) fn restore_layout(
        &mut self,
        window: &WindowId,
        layout: &SavedLayout,
        close_others: bool,
    ) -> Result<(), ActionError> {
        let w = self.require_window(window)?;
        let checked = self.check_layout(&w, layout)?;
        let reused = self.reusable_pins(&w, layout, &checked);
        let reused_set: HashSet<TabId> = reused.iter().flatten().cloned().collect();
        let groups_before: HashMap<GroupId, Arc<TabGroup>> = self
            .s
            .groups
            .values()
            .filter(|g| g.window_id == *window)
            .map(|g| (g.id.clone(), Arc::clone(g)))
            .collect();
        self.release_reused(&reused_set);
        let existing: HashMap<String, TileFolder> = w
            .tab_ids
            .iter()
            .filter_map(|id| self.s.tabs.get(id))
            .filter_map(|t| tile_folders::folder_of(t))
            .map(|f| (f.id.clone(), f.clone()))
            .collect();
        let mut renames: Vec<(String, String)> = Vec::new();
        let folders: Vec<TileFolder> = layout
            .folders
            .iter()
            .enumerate()
            .map(|(f, spec)| {
                let name = spec.name.trim().to_owned();
                match spec.id.as_ref().and_then(|id| existing.get(id)) {
                    Some(kept) => {
                        let used = layout.tabs.iter().any(|t| t.folder == Some(f));
                        if used && kept.name != name {
                            renames.push((kept.id.clone(), name));
                        }
                        kept.clone()
                    }
                    None => TileFolder {
                        id: self.ids.tile_folder(),
                        renamed_at: (!name.is_empty()).then_some(self.now),
                        name,
                    },
                }
            })
            .collect();
        let zoom = self.s.settings.page_zoom();
        let mut placed: Vec<TabId> = Vec::with_capacity(layout.tabs.len());
        for (i, spec) in layout.tabs.iter().enumerate() {
            let pinned_group = spec
                .group
                .is_some_and(|g| layout.groups[checked.roots[g]].pinned);
            let pin = match (spec.group, spec.pin) {
                (Some(_), _) | (None, None) => None,
                (None, Some(LayoutPin::Row)) => Some(TabPin::Row),
                (None, Some(LayoutPin::Tile)) => Some(TabPin::Tile {
                    folder: spec.folder.map(|f| folders[f].clone()),
                }),
            };
            let url = crate::tabs::app_new_tab_address(spec.url.clone());
            let home = (pin.is_some() || pinned_group)
                .then(|| {
                    spec.pinned_url
                        .clone()
                        .filter(|home| !home.is_empty())
                        .unwrap_or_else(|| url.clone())
                })
                .filter(|home| !home.is_empty());
            let id = match &reused[i] {
                Some(id) => {
                    let named_home = home
                        .is_some()
                        .then(|| spec.pinned_url.clone())
                        .flatten()
                        .filter(|h| !h.is_empty());
                    if let Some(t) = self.tab_mut(id) {
                        t.pin = pin;
                        t.pinned_url = named_home;
                        t.muted = spec.muted;
                        if matches!(t.page.kind, PageKind::Idle | PageKind::Asleep) {
                            t.url = url;
                            t.title = spec.title.clone();
                            t.favicon = spec.favicon.clone();
                        }
                    }
                    id.clone()
                }
                None => {
                    let id = self.ids.tab();
                    let profile = checked.profiles[i].clone();
                    let mut tab =
                        Tab::new(id.clone(), window.clone(), profile.clone(), "", self.now);
                    tab.url = url;
                    tab.title = spec.title.clone();
                    tab.favicon = spec.favicon.clone();
                    tab.zoom = zoom;
                    tab.pin = pin;
                    tab.pinned_url = home;
                    tab.muted = spec.muted;
                    tab.page = TabPage::IDLE;
                    tab.container_id = self.owned_container(&profile, None);
                    Arc::make_mut(&mut self.s.tabs).insert(id.clone(), Arc::new(tab));
                    self.note_tab(&id, Topics::TABS, false);
                    id
                }
            };
            placed.push(id);
        }
        for (folder, name) in &renames {
            self.rename_tile_folder(window, folder, name)?;
        }
        let profiles: HashSet<&ProfileId> = checked.profiles.iter().collect();
        let others: Vec<TabId> = w
            .tab_ids
            .iter()
            .filter(|t| !reused_set.contains(*t))
            .cloned()
            .collect();
        if let Some(win) = self.window_mut(window) {
            win.tab_ids = if close_others {
                placed.iter().chain(&others).cloned().collect()
            } else {
                others.iter().chain(&placed).cloned().collect()
            };
            for (i, id) in placed.iter().enumerate() {
                win.active_tab_ids
                    .entry(checked.profiles[i].clone())
                    .or_insert_with(|| id.clone());
            }
        }
        let made = self.place_layout_groups(window, layout, &checked, &placed, &groups_before);
        for spec in &layout.splits {
            let slots = spec
                .slots
                .iter()
                .map(|slot| match slot {
                    LayoutSlot::Pane { size, tab } => SplitSlot::Pane {
                        size: *size,
                        tab_id: placed[*tab].clone(),
                    },
                    LayoutSlot::Stack {
                        size,
                        stack,
                        stack_sizes,
                    } => SplitSlot::Stack {
                        size: *size,
                        stack: [placed[stack[0]].clone(), placed[stack[1]].clone()],
                        stack_sizes: *stack_sizes,
                    },
                })
                .collect();
            let view = SplitView::new(self.ids.split(), window.clone(), spec.orientation, slots)
                .normalized();
            push_unique(&mut self.out.changes.splits, &view.id);
            self.splits_mut().insert(view.id.clone(), Arc::new(view));
        }
        self.reorder_window(window);
        let front = layout.active.map(|i| placed[i].clone()).or_else(|| {
            close_others.then(|| {
                placed
                    .iter()
                    .find(|id| !self.s.in_pinned_container(id.as_str()))
                    .unwrap_or(&placed[0])
                    .clone()
            })
        });
        if let Some(front) = &front {
            self.switch_to(front);
        }
        if close_others {
            let closing: Vec<TabId> = others
                .into_iter()
                .filter(|t| {
                    self.s
                        .tabs
                        .get(t)
                        .is_some_and(|tab| profiles.contains(&tab.profile_id))
                })
                .collect();
            if !closing.is_empty() {
                self.close_tabs_recording(&closing, false, true);
            }
        }
        self.out.window = Some(window.clone());
        self.out.tab = front;
        self.out.layout = Some(RestoredLayout {
            tabs: placed,
            groups: made,
        });
        Ok(())
    }

    fn check_layout(
        &self,
        w: &BrowserWindow,
        layout: &SavedLayout,
    ) -> Result<Checked, ActionError> {
        if !matches!(w.kind, WindowKind::Main | WindowKind::Incognito) {
            return Err(ActionError::Invalid(
                "a layout goes back into a main or private window",
            ));
        }
        let tabs = layout.tabs.len();
        if tabs == 0 {
            return Err(ActionError::Invalid("a layout needs at least one tab"));
        }
        if tabs > MAX_LAYOUT_TABS {
            return Err(ActionError::Invalid("a layout holds at most 500 tabs"));
        }
        if layout.groups.len() > MAX_LAYOUT_GROUPS {
            return Err(ActionError::Invalid("a layout holds at most 256 groups"));
        }
        if layout.folders.len() > tabs || layout.splits.len() > tabs {
            return Err(ActionError::Invalid(
                "a layout holds more folders or splits than tabs",
            ));
        }
        let private = w.kind == WindowKind::Incognito;
        let mut profiles = Vec::with_capacity(tabs);
        for spec in &layout.tabs {
            let asked = spec.profile.as_ref().or(layout.profile.as_ref());
            let profile = if private {
                if asked.is_some_and(|p| *p != w.profile_id) {
                    return Err(ActionError::Invalid(
                        "a private window holds only its own tabs",
                    ));
                }
                w.profile_id.clone()
            } else {
                let profile = asked.unwrap_or(&w.profile_id);
                if profile.is_incognito() || !self.s.profiles.contains_key(profile) {
                    return Err(ActionError::NoProfile(profile.to_string()));
                }
                profile.clone()
            };
            profiles.push(profile);
        }
        if layout
            .groups
            .iter()
            .any(|g| g.parent.is_some_and(|p| p >= layout.groups.len()))
        {
            return Err(ActionError::Invalid(
                "a group names a parent that isn't in the layout",
            ));
        }
        let roots = (0..layout.groups.len())
            .map(|g| root_of(layout, g))
            .collect::<Result<Vec<_>, _>>()?;
        let mut group_profile: Vec<Option<&ProfileId>> = vec![None; layout.groups.len()];
        for (i, spec) in layout.tabs.iter().enumerate() {
            if spec.folder.is_some_and(|f| f >= layout.folders.len()) {
                return Err(ActionError::Invalid(
                    "a tab names a folder that isn't in the layout",
                ));
            }
            if spec.group.is_some_and(|g| g >= layout.groups.len()) {
                return Err(ActionError::Invalid(
                    "a tab names a group that isn't in the layout",
                ));
            }
            if spec.folder.is_some() && spec.pin != Some(LayoutPin::Tile) {
                return Err(ActionError::Invalid("only a pinned tile sits in a folder"));
            }
            let pinned_group = spec.group.is_some_and(|g| layout.groups[roots[g]].pinned);
            if let Some(group) = spec.group {
                match spec.pin {
                    Some(LayoutPin::Tile) => {
                        return Err(ActionError::Invalid("a pinned tile can't sit in a group"));
                    }
                    Some(LayoutPin::Row) if !pinned_group => {
                        return Err(ActionError::Invalid(
                            "a pinned row can't sit in an unpinned group",
                        ));
                    }
                    _ => {}
                }
                let mut at = Some(group);
                while let Some(g) = at {
                    match group_profile[g] {
                        Some(owner) if *owner != profiles[i] => {
                            return Err(ActionError::Invalid(
                                "a group's tabs must share a profile",
                            ));
                        }
                        _ => group_profile[g] = Some(&profiles[i]),
                    }
                    at = layout.groups[g].parent;
                }
            }
            if private && (spec.pin.is_some() || pinned_group) {
                return Err(ActionError::Invalid("a private window holds no pins"));
            }
        }
        let mut split_of: Vec<bool> = vec![false; tabs];
        for split in &layout.splits {
            let panes: Vec<usize> = split.slots.iter().flat_map(LayoutSlot::tabs).collect();
            if panes.len() < 2 || panes.len() > MAX_SPLIT_PANES {
                return Err(ActionError::Invalid("a split holds two or three tabs"));
            }
            for (n, pane) in panes.iter().enumerate() {
                if *pane >= tabs {
                    return Err(ActionError::Invalid(
                        "a split names a tab that isn't in the layout",
                    ));
                }
                if split_of[*pane] || panes[..n].contains(pane) {
                    return Err(ActionError::Invalid("a tab sits in one split at most"));
                }
                split_of[*pane] = true;
                if profiles[*pane] != profiles[panes[0]] {
                    return Err(ActionError::Invalid("a split's tabs must share a profile"));
                }
            }
        }
        if layout.active.is_some_and(|a| a >= tabs) {
            return Err(ActionError::Invalid("the front tab isn't in the layout"));
        }
        Ok(Checked { profiles, roots })
    }

    fn reusable_pins(
        &self,
        w: &BrowserWindow,
        layout: &SavedLayout,
        checked: &Checked,
    ) -> Vec<Option<TabId>> {
        let mut taken: HashSet<TabId> = HashSet::new();
        layout
            .tabs
            .iter()
            .enumerate()
            .map(|(i, spec)| {
                let pinned = spec.pin.is_some()
                    || spec
                        .group
                        .is_some_and(|g| layout.groups[checked.roots[g]].pinned);
                let key = spec
                    .pin_key
                    .as_deref()
                    .filter(|k| pinned && !k.is_empty())?;
                let found = w
                    .tab_ids
                    .iter()
                    .filter(|id| !taken.contains(*id))
                    .filter_map(|id| self.s.tabs.get(id))
                    .find(|t| {
                        t.profile_id == checked.profiles[i]
                            && !t.live.peek
                            && (t.pin_key() == key || t.id.as_str() == key)
                            && self.s.in_pinned_container(t.id.as_str())
                            && self.s.group_of(t.id.as_str()).is_some() == spec.group.is_some()
                    })?
                    .id
                    .clone();
                taken.insert(found.clone());
                Some(found)
            })
            .collect()
    }

    fn release_reused(&mut self, reused: &HashSet<TabId>) {
        if reused.is_empty() {
            return;
        }
        let left = groups::leave_groups(&self.s.groups, reused);
        if left != *self.s.groups {
            self.set_groups(left);
        }
        let touched: Vec<Arc<SplitView>> = self
            .s
            .splits
            .values()
            .filter(|s| s.tab_ids().iter().any(|t| reused.contains(t)))
            .cloned()
            .collect();
        for split in touched {
            let rest = split.without_panes(reused);
            self.replace_split(&split.id, (rest.pane_count() >= 2).then_some(rest));
        }
    }

    fn place_layout_groups(
        &mut self,
        window: &WindowId,
        layout: &SavedLayout,
        checked: &Checked,
        placed: &[TabId],
        groups_before: &HashMap<GroupId, Arc<TabGroup>>,
    ) -> Vec<Option<GroupId>> {
        let mut members: Vec<Vec<TabId>> = vec![Vec::new(); layout.groups.len()];
        for (i, spec) in layout.tabs.iter().enumerate() {
            let mut at = spec.group;
            while let Some(g) = at {
                members[g].push(placed[i].clone());
                at = layout.groups[g].parent;
            }
        }
        let mut next = (*self.s.groups).clone();
        let mut made: Vec<Option<GroupId>> = vec![None; layout.groups.len()];
        for (g, spec) in layout.groups.iter().enumerate() {
            let Some(profile) = members[g]
                .first()
                .and_then(|t| self.s.tabs.get(t))
                .map(|t| t.profile_id.clone())
            else {
                continue;
            };
            let emptied = spec
                .id
                .as_ref()
                .and_then(|id| groups_before.get(id))
                .filter(|was| was.profile_id == profile && !next.contains_key(&was.id));
            let id = emptied.map_or_else(|| self.ids.group(), |was| was.id.clone());
            let mut group = TabGroup::new(
                id.clone(),
                window.clone(),
                profile,
                std::mem::take(&mut members[g]),
                self.now,
            );
            if let Some(was) = emptied {
                group.pin_key = was.pin_key.clone();
                group.created_at = was.created_at;
            }
            group.name = spec.name.trim().to_owned();
            group.icon = spec.icon.clone().filter(|icon| !icon.trim().is_empty());
            group.color = spec.color;
            group.collapsed = spec.collapsed;
            group.pinned = layout.groups[checked.roots[g]].pinned;
            next.insert(id.clone(), Arc::new(group));
            made[g] = Some(id);
        }
        for (g, spec) in layout.groups.iter().enumerate() {
            if let (Some(id), Some(parent)) = (&made[g], spec.parent.and_then(|p| made[p].clone()))
                && let Some(group) = next.get_mut(id)
            {
                Arc::make_mut(group).parent_id = Some(parent);
            }
        }
        if made.iter().any(Option::is_some) {
            self.set_groups(next);
            for id in made.iter().flatten() {
                push_unique(&mut self.out.changes.groups, id);
            }
        }
        made
    }
}
