mod common;

use ardia_state::actions::Action;
use ardia_state::ids::{TabId, WindowId};
use common::World;
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

thread_local! {
    static ALLOCATED: Cell<u64> = const { Cell::new(0) };
}

struct CountingAllocator;

unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let _ = ALLOCATED.try_with(|bytes| bytes.set(bytes.get() + layout.size() as u64));
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        let _ = ALLOCATED.try_with(|bytes| bytes.set(bytes.get() + new_size as u64));
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator;

type Bulk = fn(&mut World, &[TabId], &WindowId) -> Action;

const BULK: [(&str, Bulk); 4] = [
    ("move", |_, tabs, other| Action::MoveTabs {
        tabs: tabs.to_vec(),
        window: other.clone(),
        before: None,
    }),
    ("tear off", |_, tabs, _| Action::TearOffTabs {
        tabs: tabs[1..].to_vec(),
        frame: None,
    }),
    ("duplicate group", |world, tabs, _| {
        let grouped = world.act(Action::GroupTabs {
            tabs: tabs.to_vec(),
            name: "All".into(),
            pinned: false,
        });
        Action::DuplicateGroup {
            group: grouped.group.expect("a group"),
        }
    }),
    ("reopen group", |world, tabs, other| {
        let grouped = world.act(Action::GroupTabs {
            tabs: tabs.to_vec(),
            name: "All".into(),
            pinned: false,
        });
        world.act(Action::CloseGroup {
            group: grouped.group.expect("a group"),
        });
        Action::ReopenClosed {
            window: Some(other.clone()),
        }
    }),
];

fn cost(count: usize, bulk: Bulk) -> u64 {
    let mut world = World::new();
    let window = world.open();
    let tabs: Vec<TabId> = (0..count)
        .map(|n| world.open_tab(&window, &format!("https://site{n}.example/")))
        .collect();
    let other = world.open();
    let action = bulk(&mut world, &tabs, &other);
    let before = ALLOCATED.get();
    world.act(action);
    ALLOCATED.get() - before
}

#[test]
fn a_bulk_tab_action_settles_the_window_once_and_not_once_per_tab() {
    for (name, bulk) in BULK {
        let few = cost(50, bulk);
        let many = cost(400, bulk);
        assert!(
            many <= few * 16,
            "{name}: {many} bytes allocated for 400 tabs against {few} for 50, so the whole window is settled again after every tab"
        );
    }
}
