use super::*;

#[cfg(test)]
mod state_space;

#[cfg(test)]
thread_local! {
    static SETTLE_EVERY_TAB: std::cell::Cell<bool> =
        const { std::cell::Cell::new(false) };
}

#[derive(Default)]
pub(in crate::actions) struct MoveRun {
    last: Option<Landed>,
}

struct Landed {
    from: WindowId,
    at: usize,
    tab: TabId,
}

impl Landed {
    fn is_followed_at(&self, target: &BrowserWindow, index: usize) -> bool {
        target.tab_ids.get(self.at) == Some(&self.tab)
            && index.min(target.tab_ids.len()) == self.at + 1
    }
}

impl Tx<'_> {
    pub(in crate::actions) fn move_tab(
        &mut self,
        id: &TabId,
        window: &WindowId,
        index: usize,
    ) -> Result<(), ActionError> {
        self.move_tab_in_run(id, window, index, &mut MoveRun::default())
    }

    pub(in crate::actions) fn move_tab_in_run(
        &mut self,
        id: &TabId,
        window: &WindowId,
        index: usize,
        run: &mut MoveRun,
    ) -> Result<(), ActionError> {
        let last = run.last.take();
        let tab = self.require_listed_tab(id)?;
        let target = self.require_window(window)?;
        if !target.kind.has_tabs() {
            return Err(ActionError::Invalid("this window doesn't hold tabs"));
        }
        if target.kind == WindowKind::Incognito && !tab.profile_id.is_incognito()
            || (tab.profile_id.is_incognito() && target.id != tab.window_id)
        {
            return Err(ActionError::Invalid(
                "tabs can't move in or out of incognito windows",
            ));
        }
        let from = tab.window_id.clone();
        let loose = self.is_loose(&tab);
        let landed = last
            .filter(|last| last.from == from && last.is_followed_at(&target, index))
            .filter(|_| loose)
            .map(|last| last.at + 1);
        drop(target);
        if from == *window {
            self.sidebar_moves.insert(id.clone());
        }
        if from != *window {
            if !loose && self.move_lone_pin(id, window, index)? {
                return Ok(());
            }
            let gone = HashSet::from([id.clone()]);
            self.settle_peeks(&gone);
            self.leave_splits(id, &gone);
            let left = groups::leave_groups(&self.s.groups, &gone);
            self.set_groups(left);
            let source = self.require_window(&from)?;
            let successor = (source.active_tab_ids.get(&tab.profile_id) == Some(id))
                .then(|| self.successor(&source, &tab.profile_id, id, &gone))
                .flatten();
            drop(source);
            if let Some(w) = self.window_mut(&from) {
                w.tab_ids.retain(|t| t != id);
                match successor {
                    Some(next) => {
                        w.active_tab_ids.insert(tab.profile_id.clone(), next);
                    }
                    None => {
                        if w.active_tab_ids.get(&tab.profile_id) == Some(id) {
                            w.active_tab_ids.shift_remove(&tab.profile_id);
                        }
                    }
                }
            }
            if let Some(t) = self.tab_mut(id) {
                t.move_to_window(window);
                t.opener_id = None;
            }
        }
        if let Some(w) = self.window_mut(window) {
            if from == *window {
                w.tab_ids.retain(|t| t != id);
            }
            let at = index.min(w.tab_ids.len());
            w.tab_ids.insert(at, id.clone());
        }
        if landed.is_none() {
            self.reorder_window(window);
        }
        if from != *window {
            if landed.is_none() {
                self.reorder_window(&from);
            }
            if self
                .s
                .windows
                .get(&from)
                .is_some_and(|w| w.tab_ids.is_empty())
            {
                self.close_window(&from, false);
            }
            self.activate(id);
            run.last = self.landed_loose(id, window, from, landed);
        }
        Ok(())
    }

    fn has_split_in_group(&self, window: &WindowId) -> bool {
        let mut splits = self.s.splits.values().filter(|s| s.window_id == *window);
        splits.any(|split| {
            let grouped = &groups::group_index_arc(&self.s.groups).innermost;
            split.tab_ids().iter().any(|t| grouped.contains_key(t))
        })
    }

    pub(in crate::actions) fn index_behind(
        &mut self,
        window: &WindowId,
        id: &TabId,
    ) -> Option<usize> {
        let order = &self.s.windows.get(window)?.tab_ids;
        let at = order.iter().position(|t| t == id)?;
        self.batch_tail = Some((id.clone(), at));
        #[cfg(test)]
        if SETTLE_EVERY_TAB.get() {
            self.batch_tail = None;
        }
        Some(at + 1)
    }

    fn is_loose(&self, tab: &Tab) -> bool {
        let id = &tab.id;
        tab.pin.is_none()
            && self.s.split_of(id.as_str()).is_none()
            && !(self.s.groups.values()).any(|g| g.pinned && g.tab_ids.contains(id))
    }

    fn landed_loose(
        &self,
        id: &TabId,
        window: &WindowId,
        from: WindowId,
        at: Option<usize>,
    ) -> Option<Landed> {
        #[cfg(test)]
        if SETTLE_EVERY_TAB.get() {
            return None;
        }
        if at.is_none() && [window, &from].iter().any(|w| self.has_split_in_group(w)) {
            return None;
        }
        let order = &self.s.windows.get(window)?.tab_ids;
        let at = at.or_else(|| order.iter().position(|t| t == id))?;
        self.is_loose(self.s.tabs.get(id)?).then(|| Landed {
            from,
            at,
            tab: id.clone(),
        })
    }
}
