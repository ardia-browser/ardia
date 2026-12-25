use std::io;
use std::time::Duration;

use crate::coordinator::AppCoordinator;

const TRY_AGAIN_AFTER: Duration = Duration::from_secs(5);

#[derive(Default)]
pub(super) struct NoThread {
    timer: bool,
    #[cfg(test)]
    pub(super) refusals: u32,
}

#[cfg(test)]
pub(super) fn is_refused(coordinator: &AppCoordinator) -> bool {
    let refusals = &mut coordinator.bridge.lock().sync_init.no_thread.refusals;
    let refused = *refusals > 0;
    *refusals = refusals.saturating_sub(1);
    refused
}

pub(super) fn gave_up(coordinator: &AppCoordinator, problem: &io::Error) {
    log::warn!("[sync] sync couldn't start in the background: {problem}");
    let starts_timer = {
        let mut bridge = coordinator.bridge.lock();
        let init = &mut bridge.sync_init;
        init.building = false;
        init.cold_start = None;
        let waits = !init.choices.is_empty() && !init.closed;
        waits && !std::mem::replace(&mut init.no_thread.timer, true)
    };
    super::answer_waiters(coordinator, None);
    if starts_timer {
        let token = crate::counted::token();
        let started = coordinator.later_under("sync start", token, TRY_AGAIN_AFTER, try_again);
        if !started {
            coordinator.bridge.lock().sync_init.no_thread.timer = false;
            log::warn!("[sync] the sync settings are saved at the next sync start or the quit");
        }
    }
}

fn try_again(coordinator: &AppCoordinator) {
    let waits = {
        let mut bridge = coordinator.bridge.lock();
        bridge.sync_init.no_thread.timer = false;
        !bridge.sync_init.choices.is_empty()
    };
    if waits {
        super::warm(coordinator);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::mpsc::{Receiver, channel};
    use std::time::Instant;

    use super::super::{ChoiceAck, SyncChoice, choose_then, running, shutdown_by};
    use super::*;

    const GIVE_UP: Duration = Duration::from_secs(60);

    fn app(data: &std::path::Path, refusals: u32) -> Arc<AppCoordinator> {
        let ids = ardia_state::IdGen::with_launch("no-thread");
        let app = AppCoordinator::new(
            Arc::new(crate::test_fixtures::fresh_store(ids)),
            Arc::new(ardia_engine::MockBrowserEngine::started()),
            crate::CoordinatorConfig {
                data_dir: Some(data.to_owned()),
                scratch: true,
                ..Default::default()
            },
        );
        app.bridge.lock().sync_init.no_thread.refusals = refusals;
        app
    }

    fn turn_history_off(app: &AppCoordinator) -> Receiver<bool> {
        let (tell, told) = channel();
        let ack = ChoiceAck::new(move |landed| tell.send(landed).unwrap());
        choose_then(app, SyncChoice::Type("history".into(), false), Some(ack));
        told
    }

    fn history_syncs(data: &std::path::Path) -> Option<bool> {
        let doc = std::fs::read(data.join("sync.json")).ok()?;
        let doc: serde_json::Value = serde_json::from_slice(&doc).unwrap();
        doc["types"]["history"].as_bool()
    }

    fn waits(app: &AppCoordinator) -> (usize, bool) {
        let bridge = app.bridge.lock();
        let init = &bridge.sync_init;
        (init.choices.len(), init.no_thread.timer)
    }

    #[test]
    fn a_choice_without_a_thread_waits_unsaved_until_a_later_try_saves_it() {
        let _scope = crate::control_scope::ControlScope::isolated();
        let data = tempfile::tempdir().unwrap();
        let app = app(data.path(), 2);
        let told = turn_history_off(&app);
        for _ in 0..2 {
            assert_eq!(waits(&app), (1, true));
            assert_eq!(history_syncs(data.path()), None, "saved by the caller");
            assert!(told.try_recv().is_err());
            try_again(&app);
        }
        let until = Instant::now() + GIVE_UP;
        while running(&app).is_none() {
            assert!(Instant::now() < until, "sync never starts");
            app.pump();
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(told.recv_timeout(GIVE_UP), Ok(true));
        assert_eq!(history_syncs(data.path()), Some(false));
        assert_eq!(waits(&app), (0, false));
        shutdown_by(&app, Instant::now() + GIVE_UP);
    }

    #[test]
    fn a_choice_that_never_gets_a_thread_is_saved_by_the_quit() {
        let _scope = crate::control_scope::ControlScope::isolated();
        let data = tempfile::tempdir().unwrap();
        let app = app(data.path(), u32::MAX);
        let told = turn_history_off(&app);
        assert!(shutdown_by(&app, Instant::now() + GIVE_UP).succeeded);
        assert_eq!(told.try_recv(), Ok(true));
        assert_eq!(history_syncs(data.path()), Some(false));
        try_again(&app);
        assert_eq!(waits(&app), (0, false));
    }
}
