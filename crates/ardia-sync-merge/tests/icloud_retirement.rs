use ardia_sync_merge::scope::{FileKind, FileMeta, RetirementDelegation};
use ardia_sync_merge::{Listing, ScopeOptions, ScopeState, Transport, TransportError, compact};
use std::cell::{Cell, RefCell};
#[derive(Default)]
struct Spy {
    writes: Cell<usize>,
    deletes: RefCell<Vec<String>>,
}
impl Transport for Spy {
    fn write(&self, _: &str, _: &str) -> Result<String, TransportError> {
        let n = self.writes.get() + 1;
        self.writes.set(n);
        Ok(format!("test-snapshot-{n}"))
    }
    fn read(&self, _: &str, _: &[String]) -> Result<Listing, TransportError> {
        Ok(Listing::default())
    }
    fn remove(&self, _: &str, ids: &[String]) -> Result<(), TransportError> {
        self.deletes.borrow_mut().extend_from_slice(ids);
        Ok(())
    }
}
fn options() -> ScopeOptions<'static> {
    ScopeOptions {
        retirement_delegation: Some(RetirementDelegation {
            scope: "p:qa".into(),
            from: "WINDOWS".into(),
            to: "MAC".into(),
        }),
        ..Default::default()
    }
}
fn state() -> ScopeState {
    let mut s = ScopeState::default();
    s.vv.insert("WINDOWS".into(), 1);
    s.files.insert(
        "test-log-id".into(),
        FileMeta {
            d: "WINDOWS".into(),
            k: FileKind::Log,
            s: Some(1),
            vv: None,
            at: 100,
            b: Some(30),
        },
    );
    s
}
#[test]
fn delegated_round_does_not_write_or_forget_known_files() {
    let mut s = state();
    let spy = Spy::default();
    let mut o = options();
    assert!(!compact(&mut s, &spy, "p:qa", "WINDOWS", 4_000_100, &mut o, false).unwrap());
    assert_eq!(spy.writes.get(), 0);
    assert!(spy.deletes.borrow().is_empty());
    assert!(s.files.contains_key("test-log-id"));
}
#[test]
fn forced_follower_checkpoint_publishes_without_retiring_then_mac_cleans() {
    let mut s = state();
    let spy = Spy::default();
    let mut o = options();
    let now = 4_000_100;
    assert!(compact(&mut s, &spy, "p:qa", "WINDOWS", now, &mut o, true).unwrap());
    assert_eq!(spy.writes.get(), 1);
    assert!(spy.deletes.borrow().is_empty());
    assert!(s.files.contains_key("test-log-id"));
    assert!(
        compact(
            &mut s,
            &spy,
            "p:qa",
            "MAC",
            now + 1,
            &mut ScopeOptions::default(),
            true
        )
        .unwrap()
    );
    assert_eq!(spy.deletes.borrow().as_slice(), ["test-log-id"]);
    assert!(!s.files.contains_key("test-log-id"));
}
#[test]
fn ordinary_unchanged_for_mismatched_scope_and_unconfigured_client() {
    for (scope, mut o) in [("other", options()), ("p:qa", ScopeOptions::default())] {
        let mut s = state();
        let spy = Spy::default();
        assert!(compact(&mut s, &spy, scope, "WINDOWS", 4_000_100, &mut o, true).unwrap());
        assert_eq!(spy.deletes.borrow().as_slice(), ["test-log-id"]);
    }
}
#[test]
fn designated_cleaner_respects_one_hour_grace_and_uncovered_records() {
    let mut s = state();
    let spy = Spy::default();
    let mut o = options();
    assert!(compact(&mut s, &spy, "p:qa", "MAC", 3_599_999, &mut o, true).unwrap());
    assert!(spy.deletes.borrow().is_empty());
    s.vv.clear();
    assert!(compact(&mut s, &spy, "p:qa", "MAC", 4_000_100, &mut o, true).unwrap());
    assert!(s.files.contains_key("test-log-id"));
}
