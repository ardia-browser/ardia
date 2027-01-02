use super::*;

pub(super) struct CompactSplits<'a> {
    state: &'a BrowserState,
    loose: HashMap<&'a str, &'a Arc<Tab>>,
}

impl<'a> CompactSplits<'a> {
    pub(super) fn of(state: &'a BrowserState, tiles: &'a [Arc<Tab>]) -> Self {
        let loose = tiles
            .iter()
            .filter(|tile| tile.pin.as_ref().and_then(TabPin::folder).is_none())
            .map(|tile| (tile.id.as_str(), tile))
            .collect();
        CompactSplits { state, loose }
    }

    pub(super) fn showing(&self, tab: &Tab) -> Option<&'a Arc<SplitView>> {
        self.state.split_of(tab.id.as_str()).filter(|split| {
            split.compact
                && split
                    .tab_ids()
                    .iter()
                    .all(|id| self.loose.contains_key(id.as_str()))
        })
    }

    pub(super) fn members(&self, split: &SplitView) -> Vec<Arc<Tab>> {
        split
            .tab_ids()
            .iter()
            .filter_map(|id| self.loose.get(id.as_str()).map(|tab| Arc::clone(tab)))
            .collect()
    }
}
