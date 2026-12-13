//! What Settings is told the updater is doing. A scheduled check, a download
//! and an install the person asked for all keep a backend busy, so its busy
//! flag alone can't say which of them is running.

use std::cell::{Cell, RefCell};

use ardia_ui::host::UpdaterSession;

use super::{STAGED_ACTION, StagedAction};

type Listener = Box<dyn Fn()>;

thread_local! {
    static INSTALLING: Cell<bool> = const { Cell::new(false) };
    static LISTENER: RefCell<Option<Listener>> = const { RefCell::new(None) };
}

/// Who to tell when the waiting update or what the updater is doing changes.
pub(super) fn listen(listener: impl Fn() + 'static) {
    LISTENER.with(|slot| *slot.borrow_mut() = Some(Box::new(listener)));
}

/// Tells the windows the updater changed. The waiting update is the same before
/// an install starts and after it ends, so `set_pending` announces neither.
pub(super) fn notify() {
    LISTENER.with(|slot| {
        if let Some(listener) = slot.borrow().as_ref() {
            listener();
        }
    });
}

/// Marks the install the person asked for as under way or over, from the press
/// of Update Now to its end, and tells the windows when that changes. Returns
/// whether one was under way before. macOS reads its installs off Sparkle's
/// stages instead (`staged_install_under_way`).
#[cfg(any(target_os = "linux", windows, test))]
pub(super) fn set_installing(on: bool) -> bool {
    let was = INSTALLING.with(|installing| installing.replace(on));
    if was != on {
        notify();
    }
    was
}

fn staged_install_under_way() -> bool {
    super::INSTALLING.with(|installing| installing.borrow().is_some())
        || STAGED_ACTION
            .with(|action| matches!(action.borrow().as_ref(), Some((_, StagedAction::Install))))
}

/// The session Settings shows. An install outranks a busy backend, which is
/// busy for checks and downloads alike (and idle in the moment between a
/// download and its install).
pub(super) fn session(backend_busy: bool) -> UpdaterSession {
    if INSTALLING.with(Cell::get) || staged_install_under_way() {
        UpdaterSession::Installing
    } else if backend_busy {
        UpdaterSession::Checking
    } else {
        UpdaterSession::Idle
    }
}

#[cfg(test)]
mod tests {
    use std::rc::Rc;

    use super::*;

    fn told() -> Rc<Cell<u32>> {
        let told = Rc::new(Cell::new(0));
        let counter = told.clone();
        super::super::on_pending_change(move || counter.set(counter.get() + 1));
        told
    }

    #[test]
    fn a_busy_backend_is_a_check_until_the_person_installs() {
        assert_eq!(session(false), UpdaterSession::Idle);
        assert_eq!(session(true), UpdaterSession::Checking);
        let told = told();
        assert!(!set_installing(true));
        assert_eq!(session(true), UpdaterSession::Installing);
        assert_eq!(
            session(false),
            UpdaterSession::Installing,
            "the moment between a download and its install leaves the backend idle"
        );
        assert!(set_installing(true), "it was already under way");
        assert_eq!(told.get(), 1, "only the change is announced");
        assert!(set_installing(false));
        assert_eq!(told.get(), 2, "its end is announced too");
        assert!(!set_installing(false));
        assert_eq!(told.get(), 2);
        assert_eq!(session(true), UpdaterSession::Checking);
    }

    #[test]
    fn a_staged_install_counts_from_the_ask_to_the_end_of_its_cycle() {
        let ask = |action| STAGED_ACTION.with(|slot| *slot.borrow_mut() = action);
        ask(Some(("142".into(), StagedAction::Drop)));
        assert_eq!(session(true), UpdaterSession::Checking, "a drop isn't one");
        ask(Some(("142".into(), StagedAction::Install)));
        assert_eq!(session(false), UpdaterSession::Installing, "asked for");
        ask(None);
        super::super::INSTALLING.with(|slot| *slot.borrow_mut() = Some("142".into()));
        assert_eq!(session(true), UpdaterSession::Installing, "answered");
        super::super::INSTALLING.with(|slot| *slot.borrow_mut() = None);
        assert_eq!(session(true), UpdaterSession::Checking);
    }
}
