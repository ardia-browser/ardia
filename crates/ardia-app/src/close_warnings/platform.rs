use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};

use futures::channel::oneshot;
use futures::future::{Either, select};

use crate::close_warnings::{CANCEL, Warning, WarningAnswer, WarningAsk, WarningKind};
use crate::coordinator::AppCoordinator;

static LAST_REQUEST: AtomicU64 = AtomicU64::new(0);

thread_local! {
    static SHOWN: RefCell<HashMap<u64, oneshot::Sender<()>>> = RefCell::new(HashMap::new());
}

pub(crate) fn take_away(request: u64) -> bool {
    SHOWN
        .with(|shown| shown.borrow_mut().remove(&request))
        .is_some_and(|withdraw| withdraw.send(()).is_ok())
}

impl AppCoordinator {
    pub(crate) fn show_warning(
        &self,
        warning: &Warning,
        sheet_only: bool,
        _dismissable_as: Option<&str>,
        ask: &WarningAsk,
        answer: oneshot::Sender<WarningAnswer>,
    ) {
        let seen = warning.kind == WarningKind::Quitting || self.a_person_can_see_questions();
        if seen {
            let confirmed = self.ask_confirm_with(
                warning.window.clone(),
                warning.title.clone(),
                warning.message.clone(),
                warning.confirm.clone(),
                CANCEL,
            );
            let request = LAST_REQUEST.fetch_add(1, Ordering::Relaxed) + 1;
            let (withdraw, withdrawn) = oneshot::channel();
            SHOWN.with(|shown| shown.borrow_mut().insert(request, withdraw));
            ask.showing(Some(request));
            let asked = ask.clone();
            self.spawn(async move {
                let given = match select(confirmed, withdrawn).await {
                    Either::Left((given, _)) => given,
                    Either::Right(_) => Ok(false),
                };
                SHOWN.with(|shown| shown.borrow_mut().remove(&request));
                if sheet_only && given.is_err() {
                    asked.had_none();
                }
                let _ = answer.send(WarningAnswer {
                    confirmed: given.unwrap_or_default(),
                    suppressed: false,
                    dismissed: false,
                });
            });
        } else {
            ask.had_none();
            log::info!(
                "{:?} needs a person to see it, and nobody can here",
                warning.kind
            );
            let _ = answer.send(WarningAnswer::default());
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, mpsc};
    use std::time::{Duration, Instant};

    use ardia_engine::MockBrowserEngine;
    use ardia_platform::LogicalRect;
    use ardia_state::ids::IdGen;
    use ardia_state::settings::SettingsPatch;
    use ardia_state::windows::WindowKind;
    use ardia_state::{Action, NewTab};
    use serde_json::{Value, json};

    use super::*;
    use crate::ShellEffect;
    use crate::control_ops::table::{Run, find};
    use crate::host_window::fake::{DesktopProfile, FakeHostWindowBridge, FakeWindowEntry};

    const NOBODY: u64 = u64::MAX;

    #[test]
    fn closing_a_window_from_the_command_line_asks_in_that_window() {
        let _scope = crate::control_scope::ControlScope::isolated();
        let store = Arc::new(crate::test_fixtures::fresh_store(IdGen::with_launch("ask")));
        let app = AppCoordinator::new(
            store,
            Arc::new(MockBrowserEngine::started()),
            crate::CoordinatorConfig::default(),
        );
        app.start();
        app.pump();
        app.dispatch_quietly(Action::UpdateSettings {
            patch: SettingsPatch::new().set("warnBeforeClosingWindow", true),
            from_sync: false,
        });
        let window = app
            .dispatch_action(Action::OpenWindow {
                kind: WindowKind::Main,
                profile: None,
                url: Some("https://one.example/".into()),
                frame: None,
            })
            .expect("a window")
            .window
            .expect("its id");
        app.dispatch_quietly(Action::NewTab {
            window: window.clone(),
            tab: NewTab {
                url: Some("https://two.example/".into()),
                ..NewTab::default()
            },
        });
        app.pump();
        let bridge = FakeHostWindowBridge::for_profile(DesktopProfile::Windows);
        bridge.set_window(
            window.clone(),
            FakeWindowEntry::visible(1, LogicalRect::new(0.0, 0.0, 900.0, 600.0)),
        );
        let _bridge = crate::host_window::install_test_bridge(bridge);
        let ask = |connection| {
            app.take_effects();
            let (done, reply) = mpsc::channel();
            let Run::Later(close) = find("windows.close").expect("the method").run else {
                panic!("windows.close answers later");
            };
            close(
                &app,
                connection,
                json!({ "window": window.as_str() }),
                Box::new(move |answer| done.send(answer).expect("a waiting test")),
            );
            let asked = app
                .take_effects()
                .into_iter()
                .find_map(|effect| match effect {
                    ShellEffect::Confirm(request) => Some(request),
                    _ => None,
                });
            let asked = asked.expect("a question for the shell");
            assert_eq!(asked.window.as_ref(), Some(&window));
            assert_eq!(asked.confirm, "Close All Tabs");
            (asked.id, reply)
        };
        let answer = |reply: mpsc::Receiver<Result<Value, crate::ipc::ControlError>>| {
            let deadline = Instant::now() + Duration::from_secs(10);
            loop {
                app.pump();
                app.poll_parked();
                if let Ok(answer) = reply.try_recv() {
                    return answer.map_err(|problem| problem.message);
                }
                assert!(Instant::now() < deadline, "windows.close never answered");
                std::thread::sleep(Duration::from_millis(5));
            }
        };
        let is_open = || app.store().snapshot().window(window.as_str()).is_some();

        let (id, reply) = ask(NOBODY);
        assert!(app.confirm_wanted(id));
        let message = answer(reply).expect_err("its caller left");
        assert!(!app.confirm_wanted(id));
        assert!(message.contains("took the question away"), "{message}");

        let (id, reply) = ask(0);
        app.answer_confirm(id, false);
        let message = answer(reply).expect_err("Cancel keeps it");
        assert!(message.contains("was canceled"), "{message}");

        let (id, reply) = ask(0);
        app.unanswered_confirm(id);
        let message = answer(reply).expect_err("no window could show it");
        assert!(message.contains("nobody can see"), "{message}");
        assert!(is_open());
        assert!(SHOWN.with(|shown| shown.borrow().is_empty()));

        let (id, reply) = ask(0);
        app.answer_confirm(id, true);
        assert_eq!(answer(reply), Ok(json!({ "ok": true })));
        assert!(!is_open());
    }
}
