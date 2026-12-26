use super::*;

pub fn drags_split(s: &ActiveDrag) -> bool {
    split_row_id(&s.tab).is_some()
}

pub fn begin_tiles(window: &str, members: Vec<TabId>) {
    with_drag(window, |s| s.moving = Rc::new(members));
}

pub fn begin_leaving_split(window: &str) {
    with_drag(window, |s| s.leaves_split = true);
}

fn leaves_split(state: &ActiveDrag) -> bool {
    state.leaves_split
        && state.moving.len() < 2
        && matches!(
            state.aim.spot,
            Some(
                DropSpot::BeforeRow(_)
                    | DropSpot::AfterRow(_)
                    | DropSpot::RowsEnd
                    | DropSpot::PinnedEnd
                    | DropSpot::Tile(_)
                    | DropSpot::Folder(..)
            )
        )
}

impl DropContext {
    pub(super) fn keep_splits_whole(&self, tab: &TabId, state: &ActiveDrag, out: &mut Vec<Msg>) {
        if leaves_split(state) && !out.is_empty() {
            out.insert(0, Msg::Store(Action::RemoveFromSplit { tab: tab.clone() }));
        }
        if let Some(regroup) = self.tiles_regrouped(state, out) {
            out.push(Msg::Store(regroup));
        }
    }

    pub(super) fn split_onto_tiles(&self, moving: Vec<TabId>, index: usize) -> Vec<Msg> {
        let before = self
            .tiles
            .iter()
            .filter(|tile| !moving.contains(tile))
            .nth(index)
            .cloned();
        vec![Msg::Store(Action::DropTabsInProfile {
            tabs: moving,
            profile: self.profile.clone(),
            before,
            lane: ardia_state::actions::ProfileLane::Tile,
        })]
    }

    fn tiles_regrouped(&self, state: &ActiveDrag, out: &[Msg]) -> Option<Action> {
        if state.kind != DragKind::Tile || state.moving.len() < 2 {
            return None;
        }
        let mut before = None;
        for msg in out {
            match msg {
                Msg::DropTab {
                    tab,
                    before: at,
                    pin: Some(false),
                    ..
                } if state.moving.contains(tab) => before = Some(at.clone()),
                _ => return None,
            }
        }
        Some(Action::MoveTabs {
            tabs: state.moving.to_vec(),
            window: ardia_state::WindowId::from(self.window.as_str()),
            before: before?,
        })
    }
}
