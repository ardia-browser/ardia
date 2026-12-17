use super::*;

fn regular(w: &BrowserWindow) -> bool {
    w.kind == WindowKind::Main && !w.profile_id.is_incognito()
}

fn priority(tab: &Tab) -> (bool, bool, bool) {
    (
        tab.page.has_page(),
        tab.live.discarded || tab.page.wake.is_some(),
        tab.page.is_asleep(),
    )
}

fn independent_page(tab: &Tab, owner: &Tab) -> bool {
    tab.container_id != owner.container_id
        || tab.page.has_page()
        || (tab.page.wake.is_some() && (tab.url != owner.url || tab.page.wake != owner.page.wake))
        || (tab.live.discarded && !owner.live.discarded)
}

impl Tx<'_> {
    pub(super) fn merge_windows(&mut self, window: &WindowId) -> Result<(), ActionError> {
        let target = self.require_window(window)?;
        if !regular(&target) {
            return Err(ActionError::Invalid("only regular windows can merge"));
        }
        let sources: Vec<_> = self
            .s
            .window_order
            .iter()
            .filter(|id| *id != window)
            .filter_map(|id| self.s.windows.get(id))
            .filter(|w| regular(w))
            .cloned()
            .collect();
        if sources.is_empty() {
            return Ok(());
        }
        let moving: HashSet<_> = sources.iter().map(|w| w.id.clone()).collect();
        let mut slots = Vec::new();
        let mut families: IndexMap<String, Vec<Arc<Tab>>> = IndexMap::new();
        for w in std::iter::once(&target).chain(&sources) {
            for id in &w.tab_ids {
                let t = self.require_listed_tab(id)?;
                if crate::pin_share::shares(self.s, Some(&t)) {
                    families
                        .entry(crate::tab_share::family_key(&t))
                        .or_default()
                        .push(t);
                }
                slots.push(id.clone());
            }
        }
        let mut replace = HashMap::new();
        let mut extra = HashSet::new();
        for family in families.values().filter(|family| family.len() > 1) {
            let Some(owner) = family.iter().rev().max_by_key(|t| priority(t)) else {
                continue;
            };
            let mut placed = false;
            for t in family {
                if t.id != owner.id && independent_page(t, owner) {
                    let key = self.ids.tab().to_string();
                    self.edit_tab(&t.id, Topics::TABS, false, |t| t.pin_key = Some(key))?;
                    continue;
                }
                if placed {
                    extra.insert(t.id.clone());
                }
                placed = true;
                if t.id != owner.id {
                    replace.insert(t.id.clone(), owner.id.clone());
                }
            }
        }
        slots.retain(|id| !extra.contains(id));
        let remap = |id: &mut TabId| {
            if let Some(owner) = replace.get(id) {
                *id = owner.clone();
            }
        };
        for id in &mut slots {
            remap(id);
            if replace.is_empty() && self.s.tabs[&*id].window_id == *window {
                continue;
            }
            let tab = self
                .tab_mut(id)
                .ok_or(ActionError::Invalid("missing merged tab"))?;
            tab.window_id = window.clone();
            if let Some(opener) = &mut tab.opener_id {
                remap(opener);
            }
            if let Some(previous) = &mut tab.close_return_to {
                remap(previous);
            }
        }
        if let Some(w) = self.window_mut(window) {
            w.tab_ids = slots;
            for id in w
                .active_tab_ids
                .values_mut()
                .chain(w.chrome.selection.iter_mut())
                .chain(w.chrome.selection_anchor.iter_mut())
            {
                remap(id);
            }
        }
        if !self.s.groups.is_empty() {
            let mut groups = groups::leave_groups(&self.s.groups, &extra);
            for g in groups.values_mut() {
                if moving.contains(&g.window_id) || g.window_id == *window {
                    let g = Arc::make_mut(g);
                    g.window_id = window.clone();
                    g.tab_ids.iter_mut().for_each(remap);
                    if let Some(id) = &mut g.pinned_opener_id {
                        remap(id);
                    }
                }
            }
            self.set_groups(groups);
        }
        if self
            .s
            .splits
            .values()
            .any(|s| moving.contains(&s.window_id))
        {
            for split in self.splits_mut().values_mut() {
                if moving.contains(&split.window_id) {
                    Arc::make_mut(split).window_id = window.clone();
                }
            }
        }
        if !replace.is_empty() {
            Arc::make_mut(&mut self.s.tabs).retain(|id, _| !replace.contains_key(id));
            for id in replace.keys() {
                self.note_tab(id, Topics::TABS, false);
            }
        }
        for source in sources {
            if let Some(w) = self.window_mut(&source.id) {
                w.tab_ids.clear();
                w.active_tab_ids.clear();
            }
            self.close_window(&source.id, false);
        }
        self.reorder_window(window);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matching_pin_keys_do_not_discard_independent_pages() {
        for page in [
            TabPage::LOADED,
            TabPage {
                wake: Some("restore".into()),
                ..TabPage::ASLEEP
            },
        ] {
            let mut s = crate::pin_share::tests::two_windows();
            let copy = TabId::new("b");
            Arc::make_mut(Arc::make_mut(&mut s.tabs).get_mut(&copy).unwrap()).page = page.clone();
            let (next, _) = s
                .reduce(
                    Action::MergeAllWindows {
                        window: WindowId::new("w1"),
                    },
                    100,
                    &IdGen::new(0),
                )
                .unwrap();
            let original = &next.tabs[&TabId::new("a")];
            assert!(original.page.has_page());
            assert_eq!(next.tabs[&copy].page, page);
            assert_ne!(original.pin_key(), next.tabs[&copy].pin_key());
        }
    }
}
