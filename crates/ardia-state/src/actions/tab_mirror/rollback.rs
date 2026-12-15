use super::{Leaving, list_section};
use crate::actions::pin_mirror::{self, is_regular};
use crate::actions::{ActionError, Topics, Tx, reduce};
use crate::groups;
use crate::ids::{TabId, WindowId};
use crate::state::BrowserState;
use crate::tabs::Tab;
use crate::windows::{BrowserWindow, WindowKind};
use std::collections::HashSet;
use std::sync::Arc;

impl Tx<'_> {
    pub(crate) fn return_moved_tab(
        &mut self,
        id: &TabId,
        source: &WindowId,
        previous: Option<&BrowserWindow>,
        before: &BrowserState,
    ) -> Result<(), ActionError> {
        if self.s.split_of(id.as_str()).is_some() {
            self.remove_from_split(id.clone())?;
        }
        let page = self.require_listed_tab(id)?;
        let restored = !self.s.windows.contains_key(source);
        if restored {
            let mut window = previous.cloned().unwrap_or_else(|| {
                let kind = if page.is_incognito() {
                    WindowKind::Incognito
                } else {
                    WindowKind::Main
                };
                BrowserWindow::new(source.clone(), kind, page.profile_id.clone(), self.now)
            });
            window.tab_ids.clear();
            window.active_tab_ids.clear();
            window.chrome = Default::default();
            Arc::make_mut(&mut self.s.windows).insert(source.clone(), Arc::new(window));
            Arc::make_mut(&mut self.s.window_order).push(source.clone());
            Arc::make_mut(&mut self.s.focus_order).push(source.clone());
            self.note_window(source, Topics::WINDOWS | Topics::FOCUS);
        }
        if !is_regular(self.s.windows.get(source)) || !crate::pin_share::shares(self.s, Some(&page))
        {
            let index = previous
                .and_then(|w| w.tab_ids.iter().position(|t| t == id))
                .unwrap_or(usize::MAX);
            self.return_unshared_tab(id, source, index, restored)?;
            return reduce::validate_batch_sidebars(self.s, before);
        }
        reduce::validate_batch_sidebars(self.s, before)?;
        let copy = match crate::pin_share::handoff_copy(self.s, &page, source) {
            Some(copy) => copy.id.clone(),
            None => self.restore_handoff_copy(&page, source)?,
        };
        if let Some(split) = self.s.split_of(copy.as_str()).cloned() {
            let origin = split.origins.get(&copy).cloned();
            self.fill_pane(&split.id, &copy, id)?;
            self.set_pane_origin(&split.id, Some(&copy), origin.map(|o| (id.clone(), o)));
        }
        let swapped = self.s.clone();
        crate::pin_share::swap_pages(self.s, &swapped.tabs[id], &swapped.tabs[&copy]);
        self.out.changes.note_settled(&swapped, self.s);
        if restored {
            self.activate_in_place(id);
        }
        Ok(())
    }

    fn return_unshared_tab(
        &mut self,
        id: &TabId,
        window: &WindowId,
        index: usize,
        restored: bool,
    ) -> Result<(), ActionError> {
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
        if from == *window {
            self.sidebar_moves.insert(id.clone());
        }
        if from != *window {
            self.settle_peeks(&HashSet::from([id.clone()]));
            let gone = HashSet::from([id.clone()]);
            let (mut carried, dissolved) = self.detach_from_splits(&gone);
            if let Some(origin) = carried.shift_remove(id) {
                self.restore_origin_pin(id, &origin);
            }
            self.restore_dissolved_origins(dissolved);
            let left = groups::leave_groups(&self.s.groups, &gone);
            self.set_groups(left);
            let source = self.require_window(&from)?;
            let successor = (source.active_tab_ids.get(&tab.profile_id) == Some(id))
                .then(|| self.successor(&source, &tab.profile_id, id, &gone))
                .flatten();
            if let Some(w) = self.window_mut(&from) {
                w.tab_ids.retain(|t| t != id);
                w.chrome.selection.retain(|t| t != id);
                if w.chrome.selection_anchor.as_ref() == Some(id) {
                    w.chrome.selection_anchor = w.chrome.selection.first().cloned();
                }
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
                t.window_id = window.clone();
                t.opener_id = None;
            }
        }
        if let Some(w) = self.window_mut(window) {
            w.tab_ids.retain(|t| t != id);
            let at = index.min(w.tab_ids.len());
            w.tab_ids.insert(at, id.clone());
        }
        self.reorder_window(window);
        if from != *window {
            self.reorder_window(&from);
            if self
                .s
                .windows
                .get(&from)
                .is_some_and(|w| w.tab_ids.is_empty())
            {
                self.close_window(&from, false);
            }
            let has_active = self
                .s
                .windows
                .get(window)
                .and_then(|w| w.active_tab_ids.get(&tab.profile_id))
                .is_some_and(|active| {
                    self.s
                        .tab(active.as_str())
                        .is_some_and(|t| t.window_id == *window)
                });
            let same_profile = self
                .s
                .windows
                .get(window)
                .is_some_and(|w| w.profile_id == tab.profile_id);
            if restored || (!has_active && same_profile) {
                self.activate(id);
            } else if !has_active && let Some(w) = self.window_mut(window) {
                w.active_tab_ids.insert(tab.profile_id.clone(), id.clone());
            }
        }
        Ok(())
    }

    fn restore_handoff_copy(
        &mut self,
        page: &Tab,
        source: &WindowId,
    ) -> Result<TabId, ActionError> {
        let destination = self.require_window(&page.window_id)?;
        let profile = &page.profile_id;
        if self.s.in_pinned_container(page.id.as_str()) {
            let pins = pin_mirror::pinned_section(self.s, &destination, profile);
            let restores = self.conform(source, profile, &pins);
            if !restores.is_empty() {
                self.restore_dissolved_origins(
                    restores
                        .into_iter()
                        .map(|(t, o)| (source.clone(), t, o))
                        .collect(),
                );
            }
        } else {
            let tabs = list_section(self.s, &destination, profile);
            self.conform_list(source, profile, &tabs, Leaving::KeepPages, None);
        }
        crate::pin_share::handoff_copy(self.s, page, source)
            .map(|copy| copy.id.clone())
            .ok_or(ActionError::Invalid(
                "the tab's mirror could not be restored",
            ))
    }
}
