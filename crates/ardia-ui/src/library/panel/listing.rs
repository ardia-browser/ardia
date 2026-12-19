use super::*;

#[derive(Clone, Debug, PartialEq)]
pub enum Slot {
    Day(SharedString),
    Item(usize),
}

pub struct Listed<T> {
    pub items: Rc<[T]>,
    pub slots: Rc<[Slot]>,
    pub keys: Rc<[ItemKey]>,
    pub slot_keys: Rc<[SharedString]>,
    pub revision: u64,
}

pub const CARD_REVISION: u64 = 1 << 63;

pub fn card_revision(revision: u64) -> u64 {
    revision | CARD_REVISION
}

pub fn slot_keys_of(slots: &[Slot], keys: &[ItemKey]) -> Rc<[SharedString]> {
    slots
        .iter()
        .map(|slot| match slot {
            Slot::Day(title) => SharedString::from(format!("day:{title}")),
            Slot::Item(index) => slot_key(&keys[*index]),
        })
        .collect()
}

impl<T> Clone for Listed<T> {
    fn clone(&self) -> Self {
        Listed {
            items: Rc::clone(&self.items),
            slots: Rc::clone(&self.slots),
            keys: Rc::clone(&self.keys),
            slot_keys: Rc::clone(&self.slot_keys),
            revision: self.revision,
        }
    }
}

thread_local! {
    static REVISION: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

pub fn next_revision() -> u64 {
    REVISION.with(|cell| {
        let next = cell.get().wrapping_add(1);
        cell.set(next);
        next
    })
}

pub fn listed<T>(
    items: Vec<T>,
    now: i64,
    time_of: impl Fn(&T) -> Option<i64>,
    key_of: impl Fn(&T) -> ItemKey,
) -> Listed<T> {
    let groups = crate::library::days::day_groups(items, now, time_of);
    let count: usize = groups.iter().map(|group| group.items.len()).sum();
    let mut flat: Vec<T> = Vec::with_capacity(count);
    let mut slots: Vec<Slot> = Vec::with_capacity(count + groups.len());
    for group in groups {
        slots.push(Slot::Day(SharedString::from(group.title)));
        for item in group.items {
            slots.push(Slot::Item(flat.len()));
            flat.push(item);
        }
    }
    let keys: Rc<[ItemKey]> = flat.iter().map(&key_of).collect();
    let slot_keys = slot_keys_of(&slots, &keys);
    Listed {
        items: Rc::from(flat),
        slots: Rc::from(slots),
        keys,
        slot_keys,
        revision: next_revision(),
    }
}

pub fn today(now: i64) -> i64 {
    crate::library::days::day_start_in(now, &chrono::Local)
}

pub fn card_grid<'a, T>(
    list: SharedString,
    handle: &gpui::ScrollHandle,
    listed: &'a Listed<T>,
    height: f32,
) -> crate::primitives::virtual_list::VirtualList<'a> {
    use crate::primitives::virtual_list::{Columns, VirtualItem, virtual_list};
    virtual_list(list, handle)
        .items_with(
            card_revision(listed.revision),
            listed.slots.len(),
            move |at| match &listed.slots[at] {
                Slot::Day(_) => VirtualItem::header(listed.slot_keys[at].clone(), DAY_HEADER),
                Slot::Item(_) => VirtualItem::new(listed.slot_keys[at].clone(), height),
            },
        )
        .grid(Columns::Fixed(GRID_COLUMNS), height, GRID_GAP, GRID_GAP)
}

pub fn virtual_items<T>(
    listed: &Listed<T>,
) -> impl Fn(usize) -> crate::primitives::virtual_list::VirtualItem + '_ {
    move |at| match &listed.slots[at] {
        Slot::Day(_) => crate::primitives::virtual_list::VirtualItem::header(
            listed.slot_keys[at].clone(),
            DAY_HEADER,
        ),
        Slot::Item(_) => {
            crate::primitives::virtual_list::VirtualItem::new(listed.slot_keys[at].clone(), ROW)
        }
    }
}
