use std::ffi::OsStr;
use std::sync::Arc;

use gpui::{AnyWindowHandle, App, Window};
use state::{WindowId, windows::WindowKind};
use ui::UtilityWindowKind;

use crate::coordinator::AppCoordinator;
use crate::shell::{Shell, ShellBackend, ShellMode};

impl ShellBackend for Shell {
    const QUIT_WORDS: (&str, &str) = ("Quit", "quit");
    const SHOW_ONBOARDING_INTRO: bool = false;
    const NEW_WINDOWS_ASK_FOR_THE_FRONT: bool = false;
    const QUIT_QUESTIONS_ARE_APP_WIDE: bool = false;

    fn new_windows_take_the_keyboard() -> bool {
        let read = |name: &str| std::env::var_os(name);
        is_wayland_session(
            read("WAYLAND_DISPLAY").as_deref(),
            read("XDG_SESSION_TYPE").as_deref(),
        )
    }

    fn install_controls(cx: &mut App, _: ShellMode, _: &Arc<AppCoordinator>) {
        ui::alert::install_prompt_builder(cx);
    }

    fn observe_browser(
        &self,
        window: &WindowId,
        _: WindowKind,
        handle: AnyWindowHandle,
        cx: &mut App,
    ) {
        crate::host_window::backend::observe(&self.coordinator, window, handle, cx);
    }

    fn utility_placement(
        kind: ui::UtilityWindowKind,
        data_dir: Option<&std::path::Path>,
        cx: &App,
    ) -> Option<ui::UtilityPlacement> {
        crate::window_frames::saved_utility_placement(kind, data_dir, false, cx)
    }

    fn install_identity(_: &mut App) {}
    fn observe_utility(&self, _: UtilityWindowKind, _: AnyWindowHandle, _: &mut App) {}
    fn restore_minimized(_: &mut Window) {}
    fn activate_app(_: &mut App) {}
    fn dismiss_quit_question(&mut self, attempt: u64) {
        self.quit_question = std::rc::Weak::new();
        let ended = crate::close_warnings::quit_question_tag(attempt);
        crate::platform::close_warnings::withdraw(|_, tag| tag == Some(ended.as_str()));
    }
}

fn is_wayland_session(wayland_display: Option<&OsStr>, session_type: Option<&OsStr>) -> bool {
    wayland_display.is_some_and(|display| !display.is_empty())
        || session_type.is_some_and(|kind| kind == "wayland")
}

pub use crate::linux_update_kind::UpdateNotice;

impl Shell {
    pub(crate) fn show_update_notice(
        &mut self,
        notice: UpdateNotice,
        carried: crate::counted::Carried,
        cx: &mut App,
    ) {
        let state = self.coordinator.store().snapshot();
        let shown_in = self
            .coordinator
            .focused_window()
            .map(|window| window.as_str().to_owned())
            .unwrap_or_default();
        let palette = move |appearance| ui::look::Look::new(&state, &shown_in, appearance).p;
        let coordinator = Arc::downgrade(&self.coordinator);
        crate::linux_update_kind::present_notice(cx, notice, carried, palette, move |url| {
            coordinator
                .upgrade()
                .ok_or_else(|| "Ardia is quitting".to_owned())?
                .open_in_tab_of(None, url)
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ShellEffect;
    use engine::{EngineEvent, GlobalCommand, MockBrowserEngine, mock::MockCall};
    use ui::UiHost as _;

    #[gpui::test]
    fn an_ended_system_quit_leaves_no_question_behind(cx: &mut gpui::TestAppContext) {
        let _scope = crate::control_scope::ControlScope::isolated();
        cx.update(|cx| cx.set_prompt_builder(gpui::fallback_prompt_renderer));
        for downloading in [true, false] {
            let engine = Arc::new(MockBrowserEngine::started());
            let app = AppCoordinator::new(
                Arc::new(crate::test_fixtures::fresh_store(
                    state::ids::IdGen::with_launch("ended-quit"),
                )),
                engine.clone(),
                crate::CoordinatorConfig::default(),
            );
            if downloading {
                let id = format!("{}1", crate::webkit::downloads::ID_PREFIX);
                let row = serde_json::from_value(serde_json::json!({
                    "id": id,
                    "url": "https://files.example/big.zip",
                    "filename": "big.zip",
                    "state": "downloading",
                }))
                .expect("a download row");
                app.dispatch_quietly(state::Action::UpsertDownload {
                    download: Box::new(row),
                });
            } else {
                app.dispatch_quietly(state::Action::UpdateSettings {
                    patch: state::settings::SettingsPatch::new().set("warnBeforeQuitting", true),
                    from_sync: false,
                });
            }
            let windows: [AnyWindowHandle; 2] = ["left", "right"].map(|name| {
                let handle = cx.add_window(|_, _| gpui::Empty).into();
                app.register_gpui_window(WindowId::new(name), handle);
                handle
            });
            let mut shell = Shell::new(app.clone(), ShellMode::Standalone);
            let mut hears = |command: &str, attempt: &str, cx: &mut gpui::TestAppContext| {
                engine.emit(EngineEvent::MenuCommand {
                    command: command.into(),
                    arg: Some(attempt.into()),
                });
                app.pump();
                for effect in app.take_effects() {
                    if matches!(
                        effect,
                        ShellEffect::Confirm(_)
                            | ShellEffect::ComeForwardToAsk { .. }
                            | ShellEffect::ConfirmQuitWithDownloads { .. }
                            | ShellEffect::DismissQuitQuestion { .. }
                    ) {
                        cx.update(|cx| shell.apply(effect, cx));
                    }
                }
                for _ in 0..4 {
                    app.poll_parked();
                    cx.run_until_parked();
                }
            };
            let keyboard_moves_to = |window: AnyWindowHandle, cx: &mut gpui::TestAppContext| {
                let mut native = gpui::VisualTestContext::from_window(window, cx);
                native.update(|window, _| window.activate_window());
                native.run_until_parked();
            };
            let asking = |cx: &mut gpui::TestAppContext| {
                windows.map(|window| {
                    window
                        .update(cx, |_, window, _| window.has_active_prompt())
                        .expect("an open window")
                })
            };

            keyboard_moves_to(windows[0], cx);
            hears("terminateRequested", "1", cx);
            assert_eq!(asking(cx), [true, false], "downloading: {downloading}");
            hears("terminateUnanswered", "1", cx);
            assert_eq!(asking(cx), [false, false], "downloading: {downloading}");

            hears("terminateRequested", "2", cx);
            assert_eq!(asking(cx), [true, false], "downloading: {downloading}");
            keyboard_moves_to(windows[1], cx);
            hears("terminateRequested", "3", cx);
            assert_eq!(asking(cx), [false, true], "downloading: {downloading}");

            hears("terminateRequested", "4", cx);
            assert_eq!(asking(cx), [false, true], "downloading: {downloading}");
            cx.simulate_keystrokes(windows[1], "escape");
            cx.run_until_parked();
            app.poll_parked();
            assert_eq!(asking(cx), [false, false], "downloading: {downloading}");
            let answers: Vec<_> = engine
                .calls()
                .into_iter()
                .filter_map(|call| match call {
                    MockCall::Global(GlobalCommand::AnswerTerminate { quit, attempt }) => {
                        Some((quit, attempt))
                    }
                    _ => None,
                })
                .collect();
            assert_eq!(
                answers,
                [(false, Some("4".into()))],
                "downloading: {downloading}"
            );

            let mut attempt = 4;
            let mut asked_in = None;
            for steps in 0..4_u32.pow(3) {
                for place in 0..3 {
                    match steps / 4_u32.pow(place) % 4 {
                        window @ (0 | 1) => {
                            attempt += 1;
                            asked_in = Some(window as usize);
                            keyboard_moves_to(windows[window as usize], cx);
                            hears("terminateRequested", &attempt.to_string(), cx);
                        }
                        2 => {
                            asked_in = None;
                            hears("terminateUnanswered", &attempt.to_string(), cx);
                        }
                        _ => {
                            if let Some(window) = asked_in.take() {
                                cx.simulate_keystrokes(windows[window], "escape");
                                cx.run_until_parked();
                                app.poll_parked();
                            }
                        }
                    }
                    assert_eq!(
                        asking(cx),
                        [asked_in == Some(0), asked_in == Some(1)],
                        "downloading: {downloading}, steps {steps} at {place}"
                    );
                }
            }
        }
    }

    #[test]
    fn a_wayland_session_is_one_even_when_ardia_runs_under_xwayland() {
        let session = |display: &str, kind: &str| {
            is_wayland_session(Some(OsStr::new(display)), Some(OsStr::new(kind)))
        };
        assert!(session("wayland-1", "wayland"));
        assert!(session("wayland-0", "tty"));
        assert!(session("", "wayland"));
        assert!(!session("", "x11"));
        assert!(!is_wayland_session(None, None));
    }
}
