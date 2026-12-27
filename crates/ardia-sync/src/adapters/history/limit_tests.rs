use std::sync::Arc;

use ardia_state::history::{History, HistoryEntry, MAX_ENTRIES};
use ardia_state::sync_engine::scope::ScopeState;
use ardia_state::{BrowserState, ProfileId};

use crate::adapters::CycleContext;
use crate::adapters::data_engine::fake;
use crate::adapters::history::adapter;
use crate::adapters::tests_support::{MemoryTransport, run_cycle};

fn page(i: usize) -> String {
    format!("https://p{i}.example/")
}

fn full_history(oldest: i64) -> History {
    History::from_entries((0..MAX_ENTRIES).map(|i| HistoryEntry {
        url: page(i),
        title: String::new(),
        favicon: None,
        visits: 1,
        last_visit: oldest + i as i64,
        visit_times: vec![oldest + i as i64],
    }))
}

fn edit(cx: &CycleContext, change: impl Fn(&mut History)) {
    cx.host.update_state(|state| {
        let mut next = state.clone();
        let engine = next.engine_profile(&ProfileId::default_profile());
        Arc::make_mut(&mut next.history).edit(engine, |history| change(history));
        (Some(next), ())
    });
    cx.view.refresh();
}

struct Device {
    cx: CycleContext,
    scope: ScopeState,
    transport: MemoryTransport,
}

impl Device {
    fn full(oldest: i64) -> Self {
        let mut state = BrowserState::default();
        let engine = state.engine_profile(&ProfileId::default_profile());
        Arc::make_mut(&mut state.history).insert(engine, Arc::new(full_history(oldest)));
        let mut device = Device {
            cx: fake::context(state, "AAAA").0,
            scope: ScopeState {
                joined: true,
                ..ScopeState::default()
            },
            transport: MemoryTransport::default(),
        };
        assert_eq!(device.sync(), Vec::<String>::new());
        device
    }

    fn sync(&mut self) -> Vec<String> {
        let written = self.transport.files_written();
        run_cycle(
            &self.transport,
            "p:x",
            &mut self.scope,
            "AAAA",
            vec![adapter(&self.cx, &ProfileId::default_profile())],
        );
        let ops = self.transport.logged_after(written).into_iter();
        let mut gone: Vec<String> = ops.filter(|(_, v)| v.is_null()).map(|(k, _)| k).collect();
        gone.sort();
        gone
    }
}

#[test]
fn deleting_one_page_of_a_full_history_deletes_only_that_page_elsewhere() {
    let now = ardia_state::store::now_ms();
    let mut device = Device::full(now - 1_000_000);
    edit(&device.cx, |history| {
        for i in 0..5 {
            history.record_visit(&format!("https://new{i}.example/"), "", None, now + i);
        }
    });
    assert_eq!(device.sync(), Vec::<String>::new());
    edit(&device.cx, |history| {
        history.remove(&page(500));
    });
    assert_eq!(device.sync(), [format!("h:{}", page(500))]);
}

#[test]
fn a_deletion_right_before_the_history_fills_up_again_still_goes_everywhere() {
    let now = ardia_state::store::now_ms();
    let mut device = Device::full(now - 1_000_000);
    edit(&device.cx, |history| {
        history.remove(&page(0));
        history.record_visit("https://new.example/", "", None, now);
    });
    assert_eq!(device.sync(), [format!("h:{}", page(0))]);
}
