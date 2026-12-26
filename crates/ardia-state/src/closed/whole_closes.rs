use super::{ClosedLists, MAX_CLOSED_TABS};
use crate::state::BrowserState;
use std::collections::HashSet;
use std::sync::Arc;

pub(crate) fn settle_closed_tabs(next: &mut BrowserState, before: &Arc<ClosedLists>) {
    if !Arc::ptr_eq(&next.closed, before) && next.closed.tabs.len() > MAX_CLOSED_TABS {
        Arc::make_mut(&mut next.closed).keep_newest(before);
    }
}

impl ClosedLists {
    pub(super) fn keep_newest(&mut self, before: &ClosedLists) {
        let remote = self.tabs.iter().filter(|c| c.closed_elsewhere).count();
        self.keep_newest_from(before, false, self.tabs.len() - remote);
        self.keep_newest_from(before, true, remote);
    }

    fn keep_newest_from(&mut self, before: &ClosedLists, elsewhere: bool, count: usize) {
        let over = count.saturating_sub(MAX_CLOSED_TABS);
        if over == 0 {
            return;
        }
        let known: HashSet<_> = before.tabs.iter().map(|c| &c.id).collect();
        let mut older = (0..self.tabs.len()).filter(|at| {
            let entry = &self.tabs[*at];
            entry.closed_elsewhere == elsewhere && known.contains(&entry.id)
        });
        let mut leaving: Vec<usize> = older.by_ref().take(over).collect();
        let batch_of = |at: usize| self.tabs[at].close_batch.as_ref();
        if let Some(batch) = older.next().and_then(batch_of) {
            while leaving
                .last()
                .is_some_and(|at| batch_of(*at) == Some(batch))
            {
                leaving.pop();
            }
        }
        let mut at = 0..;
        self.tabs.retain(|_| {
            at.next()
                .is_some_and(|at| leaving.binary_search(&at).is_err())
        });
    }
}
