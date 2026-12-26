use super::*;
pub(super) fn in_a_group(
    groups: &HashMap<TabId, GroupId>,
    folded: &HashMap<TabId, FoldedHead>,
    tab: &TabId,
) -> bool {
    groups.contains_key(tab) || folded.values().any(|head| head.members.contains(tab))
}
pub(super) fn drop_event(state: &ActiveDrag) -> &'static str {
    match state.aim.spot.as_ref() {
        Some(DropSpot::Pane(..) | DropSpot::Split(..)) => "drop.split",
        Some(DropSpot::Group(_)) => "drop.group",
        Some(DropSpot::Folder(..)) => "drop.folder",
        Some(DropSpot::PinnedEnd | DropSpot::Tile(_)) => "drop.pin",
        _ if state.subject.is_group_or_folder() => "drop.group",
        _ => "drop.tab",
    }
}

impl DropContext {
    pub fn drop(&self, drag: &TabDrag, win: &mut Window, cx: &mut App) {
        if !self.current {
            return;
        }
        let pointer = win.mouse_position();
        let reaim = with_drag(&self.window, |s| {
            if s.grip.lift.is_lifted() && s.aim.spatial.is_some() {
                s.grip.pointer = Some(pointer);
                true
            } else {
                false
            }
        });
        if reaim {
            retarget(&self.window, win, cx);
        }
        let Some(mut state) = take_drag(&self.window) else {
            return;
        };
        if state.aim.spatial.is_none() && state.aim.tab_drop_dwell.aiming() {
            state.aim.gap = state.aim.spot.clone();
        }
        crate::press_telemetry::note_drag_ended(
            self.drop_kind(drag.dragged(), &state),
            state.aim.spot.is_some(),
            state.grip.lift.is_lifted(),
        );
        if !state.grip.lift.is_lifted() {
            win.refresh();
            return;
        }
        let mut messages = self.messages(drag.dragged(), &state);
        if !messages.is_empty()
            && crate::plugins::hooks::dispatch(drop_event(&state), &self.window, cx)
        {
            messages.clear();
        }
        let unchanged = messages
            .iter()
            .all(|msg| matches!(msg, Msg::Store(Action::PushToast { .. })));
        if !unchanged {
            if let Some(under) = pinned_row_drop(&state, &messages) {
                crate::press_telemetry::note_pinned_row_drop(under);
            }
            note_drop_counts(&state, &messages);
            if let Some(pinned) = split_lane_joined(&messages, &self.pins) {
                crate::press_telemetry::note_split_joined_lane(pinned);
            }
        }
        let lanes = state.profiles.at_home().then(|| self.lanes());
        settle_after(&self.window, drag.dragged(), &state, unchanged, lanes);
        for msg in messages {
            self.emit.send(msg, win, cx);
        }
        win.refresh();
    }

    fn drop_kind(
        &self,
        tab: &TabId,
        state: &ActiveDrag,
    ) -> Option<crate::press_telemetry::SidebarDrop> {
        use crate::press_telemetry::SidebarDrop;
        let spot = state.aim.spot.as_ref()?;
        if state.subject.is_group_or_folder() {
            return None;
        }
        let known = self.pins.contains_key(tab) || self.splits.contains_key(tab);
        if matches!(spot, DropSpot::Group(_) | DropSpot::Pane(..)) {
            return None;
        }
        Some(match spot {
            DropSpot::Split(_, SplitHalf::Left) => SidebarDrop::SplitLeft,
            DropSpot::Split(_, SplitHalf::Right) => SidebarDrop::SplitRight,
            _ if !known => SidebarDrop::OtherProfile,
            DropSpot::Tile(_) | DropSpot::Folder(..) => SidebarDrop::Tile,
            DropSpot::BeforeRow(_)
            | DropSpot::AfterRow(_)
            | DropSpot::RowsEnd
            | DropSpot::PinnedEnd
            | DropSpot::Group(_)
            | DropSpot::Pane(..) => SidebarDrop::Gap,
        })
    }
}
