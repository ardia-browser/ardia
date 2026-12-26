use std::collections::HashMap;

use super::{Entry, GroupLayout, MEMBERS_INSET, Member, Slot, strip_group_width, top_key};
use ardia_state::GroupId;

use crate::sidebar::strip_drag::{MemberSlot, SlotKind, StripSlot, StripSnapshot};

pub(super) type OpenGroups = HashMap<GroupId, (Vec<f32>, GroupLayout)>;

pub(super) fn member_key(member: &Member) -> String {
    match member {
        Member::Tab(id) => id.to_string(),
        Member::Split { id, .. } => id.clone(),
        Member::Folder { id, .. } => id.to_string(),
    }
}

#[derive(Clone, Copy)]
pub(super) struct DragGeometry {
    pub(super) origin_x: f32,
    pub(super) strip_bottom: f32,
    pub(super) reduced_motion: bool,
    pub(super) default_width: f32,
}

impl DragGeometry {
    pub(super) fn snapshot(
        self,
        state: &ardia_state::BrowserState,
        entries: &[Entry],
        slots: &[Slot],
        open_groups: &OpenGroups,
    ) -> StripSnapshot {
        let strip_slots: Vec<StripSlot> = entries
            .iter()
            .filter(|e| !matches!(e, Entry::Dock(_)))
            .zip(slots.iter())
            .filter_map(|(e, slot)| {
                let key = top_key(e)?;
                let kind = match e {
                    Entry::Member(Member::Tab(id)) => SlotKind::Tab(id.clone()),
                    Entry::Member(Member::Split { tabs, .. }) => {
                        let lead = tabs.first()?.clone();
                        let split = state.split_of(lead.as_str());
                        let full = split.is_some_and(|s| {
                            s.tab_ids().len() >= ardia_state::splits::MAX_SPLIT_PANES
                        });
                        let stacked = split.is_some_and(|s| {
                            s.orientation == ardia_state::model::Orientation::Vertical
                        });
                        SlotKind::Split {
                            lead,
                            panes: tabs.clone(),
                            full,
                            stacked,
                        }
                    }
                    Entry::Group {
                        id,
                        collapsed,
                        members,
                    } => {
                        let chip_width = strip_group_width(state, id);
                        let start = slot.left + chip_width + MEMBERS_INSET;
                        SlotKind::Group {
                            id: id.clone(),
                            chip_width,
                            collapsed: *collapsed,
                            is_pinned: state.group(id.as_str()).is_some_and(|g| g.pinned),
                            members: open_groups
                                .get(id)
                                .into_iter()
                                .flat_map(|(widths, layout)| {
                                    members.iter().zip(widths).zip(&layout.offsets)
                                })
                                .map(|((member, width), offset)| MemberSlot {
                                    key: member_key(member),
                                    left: start + offset,
                                    width: *width,
                                    tabs: member.tabs(),
                                })
                                .collect(),
                        }
                    }
                    _ => return None,
                };
                Some(StripSlot {
                    key,
                    left: slot.left,
                    width: slot.width,
                    tabs: slot.tabs.clone(),
                    kind,
                })
            })
            .collect();

        StripSnapshot {
            origin_x: self.origin_x,
            strip_bottom: self.strip_bottom,
            hold_groups: state.settings.tab_hold == ardia_state::settings::TabHold::Group,
            reduced_motion: self.reduced_motion,
            default_width: self.default_width,
            slots: strip_slots,
        }
    }
}
