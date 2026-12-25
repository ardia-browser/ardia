use super::{ClosedLists, ClosedTab, MAX_CLOSED_TABS};
use crate::state::BrowserState;
use std::collections::HashSet;
use std::sync::Arc;

pub(crate) fn settle_closed_tabs(next: &mut BrowserState, prev: &BrowserState) {
    if !Arc::ptr_eq(&next.closed, &prev.closed) && next.closed.tabs.len() > MAX_CLOSED_TABS {
        Arc::make_mut(&mut next.closed).keep_newest(&prev.closed);
    }
}

impl ClosedLists {
    pub(super) fn keep_newest(&mut self, before: &ClosedLists) {
        let known: HashSet<_> = before.tabs.iter().map(|c| &c.id).collect();
        let added = self.tabs.iter().position(|c| !known.contains(&c.id));
        let older = added.unwrap_or(self.tabs.len());
        trim(&mut self.tabs, older);
    }
}

fn trim(tabs: &mut Vec<ClosedTab>, older: usize) {
    let mut over = tabs.len().saturating_sub(MAX_CLOSED_TABS).min(older);
    while over > 0
        && over < tabs.len()
        && tabs[over].close_batch.is_some()
        && tabs[over - 1].close_batch == tabs[over].close_batch
    {
        over -= 1;
    }
    tabs.drain(..over);
}
