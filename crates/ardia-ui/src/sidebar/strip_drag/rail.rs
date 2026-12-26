use std::collections::HashMap;
use std::time::Instant;

use ardia_state::{GroupId, TabId};

use super::{SlotKind, StripSlot, StripSnapshot, StripSpot};
use crate::sidebar::drag_motion::{REST_PROGRESS, ROOM_OMEGA, Slide, critical};
use crate::sidebar::strip_layout::{GAP, GROUP_MARGIN_LEFT, GROUP_MARGIN_RIGHT, GROUP_TAIL_WIDTH};

const TAIL_PULL: f32 = 45.0;

#[derive(Clone, Debug, PartialEq)]
pub struct MemberSlot {
    pub key: String,
    pub left: f32,
    pub width: f32,
    pub tabs: Vec<TabId>,
}

impl MemberSlot {
    fn is_tab(&self, tab: &TabId) -> bool {
        self.key == tab.as_str() && self.tabs.len() == 1
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Part {
    Whole,
    Chip,
    Member(usize),
    Tail,
}

#[derive(Clone, Debug)]
struct Cell {
    key: Option<String>,
    slot: usize,
    part: Part,
    is_pinned: bool,
    left: f32,
    width: f32,
}

#[derive(Clone, Debug)]
pub(super) struct Rail {
    cells: Vec<Cell>,
    shifts: Vec<Slide>,
    pub(super) home: Option<usize>,
    pub(super) drag_width: f32,
    pitch: f32,
    keeps_pin: bool,
}

pub(super) fn open_members(slot: &StripSlot) -> Option<(&GroupId, f32, &[MemberSlot])> {
    match &slot.kind {
        SlotKind::Group {
            id,
            chip_width,
            collapsed: false,
            members,
            ..
        } if !members.is_empty() => Some((id, *chip_width, members)),
        _ => None,
    }
}

pub fn is_pinned(slot: &StripSlot) -> bool {
    matches!(
        slot.kind,
        SlotKind::Group {
            is_pinned: true,
            ..
        }
    )
}

pub(super) fn is_source(slot: &StripSlot, dragged: &TabId) -> bool {
    match &slot.kind {
        SlotKind::Tab(id) => id == dragged,
        SlotKind::Group { .. } => slot.key == dragged.as_str(),
        SlotKind::Split { .. } => false,
    }
}

impl Rail {
    pub(super) fn new(snapshot: &StripSnapshot, tab: &TabId) -> Self {
        let mut cells = Vec::new();
        let mut home = None;
        let mut drag_width = snapshot.default_width;
        let mut margins = 0.0;
        let moves_group = snapshot
            .slots
            .iter()
            .any(|slot| matches!(slot.kind, SlotKind::Group { .. }) && is_source(slot, tab));
        for (slot_index, slot) in snapshot.slots.iter().enumerate() {
            let cell = |key: Option<&String>, part, left, width| Cell {
                key: key.cloned(),
                slot: slot_index,
                part,
                is_pinned: is_pinned(slot),
                left,
                width,
            };
            if is_source(slot, tab) {
                home = Some(cells.len());
                drag_width = slot.width;
                if moves_group {
                    margins = GROUP_MARGIN_LEFT + GROUP_MARGIN_RIGHT;
                }
            } else if let Some((_, chip_width, members)) =
                open_members(slot).filter(|_| !moves_group)
            {
                cells.push(cell(Some(&slot.key), Part::Chip, slot.left, chip_width));
                for (index, member) in members.iter().enumerate() {
                    if member.is_tab(tab) {
                        home = Some(cells.len());
                        drag_width = member.width;
                    } else {
                        cells.push(cell(
                            Some(&member.key),
                            Part::Member(index),
                            member.left,
                            member.width,
                        ));
                    }
                }
                let tail = slot.left + slot.width - GROUP_TAIL_WIDTH;
                cells.push(cell(None, Part::Tail, tail, GROUP_TAIL_WIDTH));
            } else {
                cells.push(cell(Some(&slot.key), Part::Whole, slot.left, slot.width));
            }
        }
        let pitch = drag_width + GAP + margins;
        for cell in cells.iter_mut().skip(home.unwrap_or(usize::MAX)) {
            cell.left -= pitch;
        }
        let shifts = cells
            .iter()
            .map(|_| Slide::resting(0.0, ROOM_OMEGA))
            .collect();
        Rail {
            cells,
            shifts,
            home,
            drag_width,
            pitch,
            keeps_pin: snapshot
                .slots
                .iter()
                .any(|slot| is_source(slot, tab) && is_pinned(slot)),
        }
    }

    pub(super) fn same_cells(&self, other: &Rail) -> bool {
        self.home == other.home
            && self.cells.len() == other.cells.len()
            && self
                .cells
                .iter()
                .zip(&other.cells)
                .all(|(old, new)| old.key == new.key && old.part == new.part)
    }

    pub(super) fn keep_motion(&mut self, old: Rail) {
        self.shifts = old.shifts;
    }

    fn room(&self, index: usize, at: Option<usize>) -> f32 {
        if at.is_some_and(|at| at <= index) {
            self.pitch
        } else {
            0.0
        }
    }

    fn rest_left(&self, index: usize) -> f32 {
        self.cells[index].left + self.room(index, self.home)
    }

    fn inside(&self, at: Option<usize>) -> Option<usize> {
        let before = self.cells.get(at?.checked_sub(1)?)?;
        matches!(before.part, Part::Chip | Part::Member(_)).then_some(before.slot)
    }

    pub(super) fn aim(&self, tab_left: f32, pointer: f32, at: Option<usize>) -> usize {
        let home_group = self.inside(self.home);
        let over_chip = self.cells.iter().enumerate().position(|(index, cell)| {
            let left = cell.left + self.room(index, at);
            cell.part == Part::Chip
                && home_group != Some(cell.slot)
                && pointer >= left
                && pointer < left + cell.width
        });
        if let Some(chip) = over_chip {
            return chip + 1;
        }
        let inside = self.inside(at);
        let place = self
            .cells
            .iter()
            .position(|cell| {
                let is_inside = inside == Some(cell.slot);
                let turn = match cell.part {
                    Part::Chip if is_inside => cell.left,
                    Part::Tail if is_inside => cell.left + TAIL_PULL,
                    Part::Tail => cell.left,
                    Part::Whole | Part::Chip | Part::Member(_) => cell.left + cell.width / 2.0,
                };
                turn >= tab_left
            })
            .unwrap_or(self.cells.len());
        self.after_pinned(place)
    }

    fn after_pinned(&self, place: usize) -> usize {
        if self.keeps_pin {
            return place;
        }
        let is_blocked =
            |cell: &&Cell| cell.is_pinned && matches!(cell.part, Part::Whole | Part::Chip);
        place + self.cells[place..].iter().take_while(is_blocked).count()
    }

    pub(super) fn spot(&self, slots: &[StripSlot], from: Option<usize>, at: usize) -> StripSpot {
        let Some(before) = at.checked_sub(1).and_then(|index| self.cells.get(index)) else {
            return StripSpot::Move(0);
        };
        let group = open_members(&slots[before.slot])
            .filter(|_| matches!(before.part, Part::Chip | Part::Member(_)));
        let Some((group, _, members)) = group else {
            let skipped = usize::from(from.is_some_and(|from| from < before.slot));
            return StripSpot::Move(before.slot + 1 - skipped);
        };
        let next = self.cells.get(at).and_then(|cell| match cell.part {
            Part::Member(index) => members[index].tabs.first().cloned(),
            _ => None,
        });
        StripSpot::InGroup {
            group: group.clone(),
            before: next,
        }
    }

    pub(super) fn whole_at_rest(&self) -> impl Iterator<Item = (usize, f32, f32)> {
        self.cells
            .iter()
            .enumerate()
            .filter(|(_, cell)| cell.part == Part::Whole)
            .map(|(index, cell)| (cell.slot, self.rest_left(index), cell.width))
    }

    pub(super) fn make_room(&mut self, at: Option<usize>, still: bool, now: Instant) -> bool {
        let mut moved = false;
        for index in 0..self.cells.len() {
            let target = self.room(index, at) - self.room(index, self.home);
            let slide = &mut self.shifts[index];
            if !still {
                moved |= slide.aim(target, now);
            } else if (slide.to - target).abs() > 1e-3 || (slide.from - target).abs() > 1e-3 {
                *slide = Slide::resting(target, ROOM_OMEGA);
                moved = true;
            }
        }
        moved
    }

    pub(super) fn moving(&self, now: Instant) -> bool {
        self.shifts.iter().any(|slide| slide.moving(now))
    }

    fn growth(&self, index: usize, now: Instant) -> f32 {
        if self.cells[index].part != Part::Chip {
            return 0.0;
        }
        let slot = self.cells[index].slot;
        self.cells
            .iter()
            .zip(&self.shifts)
            .find(|(cell, _)| cell.slot == slot && cell.part == Part::Tail)
            .map_or(0.0, |(_, tail)| {
                tail.value(now) - self.shifts[index].value(now)
            })
    }

    pub(super) fn shift(&self, key: &str, now: Instant) -> Option<(f32, f32)> {
        self.cells
            .iter()
            .position(|cell| cell.key.as_deref() == Some(key))
            .map(|index| (self.shifts[index].value(now), self.growth(index, now)))
    }

    pub(super) fn drawn(
        &self,
        slots: &[StripSlot],
        lag: &dyn Fn(&str) -> (f32, f32),
        now: Instant,
    ) -> HashMap<String, (f32, f32)> {
        self.cells
            .iter()
            .enumerate()
            .filter_map(|(index, cell)| {
                let (lag_left, lag_width) = lag(&slots[cell.slot].key);
                let left = self.rest_left(index) + self.shifts[index].value(now) + lag_left;
                let width = match cell.part {
                    Part::Chip => slots[cell.slot].width + self.growth(index, now) + lag_width,
                    _ => cell.width,
                };
                Some((cell.key.clone()?, (left, width)))
            })
            .collect()
    }
}

#[derive(Clone, Debug)]
pub(super) struct Settle {
    pub(super) tab: TabId,
    pub(super) drawn: HashMap<String, (f32, f32)>,
    pub(super) origin_x: f32,
    pub(super) since: Instant,
    pub(super) home: Option<(f32, f32)>,
    pub(super) is_placed: bool,
}

impl Settle {
    pub(super) fn done(&self, now: Instant) -> bool {
        critical(now.saturating_duration_since(self.since), ROOM_OMEGA) >= REST_PROGRESS
    }

    fn left_to_go(&self, now: Instant) -> f32 {
        1.0 - critical(now.saturating_duration_since(self.since), ROOM_OMEGA)
    }

    pub(super) fn place(&mut self, snapshot: &StripSnapshot) {
        self.is_placed = true;
        let moved = self.origin_x - snapshot.origin_x;
        let mut deltas = HashMap::new();
        let mut place = |key: &str, left: f32, width: f32| {
            if let Some((was_left, was_width)) = self.drawn.get(key) {
                deltas.insert(key.to_owned(), (was_left - left + moved, was_width - width));
            }
            if key == self.tab.as_str() {
                self.home = Some((left, width));
            }
        };
        for slot in &snapshot.slots {
            place(&slot.key, slot.left, slot.width);
            for member in open_members(slot).map_or(&[][..], |(_, _, members)| members) {
                place(&member.key, member.left, member.width);
            }
        }
        self.drawn = deltas;
    }

    pub(super) fn shift(&self, key: &str, now: Instant) -> Option<(f32, f32)> {
        let left_to_go = self.left_to_go(now);
        self.drawn
            .get(key)
            .filter(|_| self.is_placed)
            .map(|(x, width)| (x * left_to_go, width * left_to_go))
    }
}
