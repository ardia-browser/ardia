use super::{ClosedTab, MAX_CLOSED_TABS};

fn closed_together(earlier: &ClosedTab, later: &ClosedTab) -> bool {
    let same_batch = later.close_batch.is_some() && earlier.close_batch == later.close_batch;
    same_batch || earlier.closed_at == later.closed_at
}

pub(super) fn trim(tabs: &mut Vec<ClosedTab>) {
    let mut over = tabs.len().saturating_sub(MAX_CLOSED_TABS);
    while over > 0 && closed_together(&tabs[over - 1], &tabs[over]) {
        over -= 1;
    }
    tabs.drain(..over);
}
