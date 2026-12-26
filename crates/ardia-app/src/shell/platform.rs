use super::{
    App, AppCoordinator, DownloadsChoice, DownloadsQuestion, Shell, ShellEffect, WakeReceiver,
};

use std::sync::Arc;
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};

use zeroize::Zeroizing;

use crate::platform::shell_backend as native;
#[cfg(windows)]
#[path = "windows.rs"]
mod windows;

#[derive(Clone, Debug, PartialEq)]
pub enum PlatformEffect {
    ChooseSyncFolder {
        id: uuid::Uuid,
        prompt: &'static str,
    },
    ApplyAppIcon,
    UpdateNotice(native::UpdateNotice, crate::counted::Carried),
    CopyConcealed(ConcealedCopy),
}

#[derive(Clone)]
pub struct ConcealedCopy {
    text: Arc<Zeroizing<String>>,
    copied: SyncSender<bool>,
}

impl PartialEq for ConcealedCopy {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.text, &other.text)
    }
}

impl std::fmt::Debug for ConcealedCopy {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ConcealedCopy")
    }
}

impl PlatformEffect {
    pub fn copy_concealed(text: &str) -> (Self, Receiver<bool>) {
        let (copied, answer) = sync_channel(1);
        let text = Arc::new(Zeroizing::new(text.to_owned()));
        (Self::CopyConcealed(ConcealedCopy { text, copied }), answer)
    }

    pub(super) fn apply(self, shell: &mut Shell, cx: &mut App) {
        match self {
            Self::ChooseSyncFolder { id, prompt } => shell.choose_sync_folder(id, prompt, cx),
            Self::ApplyAppIcon => shell.apply_app_icon(cx),
            Self::UpdateNotice(notice, carried) => shell.show_update_notice(notice, carried, cx),
            Self::CopyConcealed(ConcealedCopy { text, copied }) => {
                if !shell.coordinator.hidden_instance() {
                    let answer = move |succeeded| {
                        let _ = copied.try_send(succeeded);
                    };
                    cx.write_concealed_to_clipboard(text.to_string(), Box::new(answer));
                }
            }
        }
    }
}

#[derive(Default)]
pub(super) struct MenuState {}

impl MenuState {
    pub(super) fn invalidate(&mut self) {}
}

pub(super) fn install_shift_layer(_: &mut App) {}

impl Shell {
    pub(super) fn sync_menu(&mut self, _: &mut App) {}

    pub(super) async fn wait_for_pump(
        &mut self,
        wakes: &mut WakeReceiver,
        _: impl FnMut(&mut Self),
    ) -> bool {
        wakes.recv().await.is_some()
    }

    fn choose_sync_folder(&self, id: uuid::Uuid, prompt: &'static str, cx: &mut App) {
        if self.coordinator.pending_sync_picker(id) {
            let paths = cx.prompt_for_paths(gpui::PathPromptOptions {
                files: false,
                directories: true,
                multiple: false,
                prompt: Some(prompt.into()),
            });
            let coordinator = self.coordinator.clone();
            self.coordinator
                .spawn_under(crate::counted::token(), async move {
                    let folder = ardia_ui::file_prompt::chosen_path(paths, "sync folder")
                        .await
                        .and_then(|path| path.into_os_string().into_string().ok());
                    coordinator.answer_sync_picker(id, folder);
                });
        }
    }

    fn apply_app_icon(&self, cx: &mut App) {
        let coordinator = self.coordinator.weak();
        crate::app_icon_choice::apply_to_windows(cx, move || {
            if let Some(coordinator) = coordinator.upgrade() {
                coordinator.effect(ShellEffect::Platform(PlatformEffect::ApplyAppIcon));
            }
        });
    }

    pub(super) fn ask_about_quitting_with_downloads(
        &mut self,
        count: u32,
        attempt: u64,
        cx: &mut App,
    ) {
        let coordinator = self.coordinator.clone();
        self.ask_about_downloads(
            None,
            DownloadsQuestion::new(count, true),
            true,
            cx,
            move |choice: DownloadsChoice| {
                if choice.leave {
                    coordinator.quit_with_downloads_confirmed(attempt);
                } else {
                    coordinator.quit_with_downloads_declined(attempt);
                }
            },
        );
    }

    pub(super) fn ask_without_a_window(
        _: &AppCoordinator,
        _: DownloadsQuestion,
        unanswerable: bool,
        answer: impl FnOnce(DownloadsChoice) + 'static,
    ) {
        log::warn!("there's no window to ask about the downloads in");
        answer(DownloadsChoice::unchosen(unanswerable));
    }

    pub(super) fn answer_dock_click(app: &AppCoordinator, cx: &mut App) {
        app.answer_dock_click(cx, |_| true, || false);
    }

    pub(super) fn note_app_active(coordinator: &AppCoordinator, active: bool, in_front: bool) {
        crate::calendar::note_app_active(coordinator, active);
        crate::global_hotkey::note_app_active(coordinator, in_front);
    }
}

#[cfg(all(test, not(windows)))]
mod tests {
    use super::*;

    use crate::sync_engine::actions::ActionContext;

    #[gpui::test]
    fn recovery_words_reach_the_clipboard_concealed_and_never_from_a_hidden_instance(
        cx: &mut gpui::TestAppContext,
    ) {
        let _scope = crate::control_scope::ControlScope::isolated();
        for (background, clipboard) in [(true, None), (false, Some("abandon art"))] {
            let store = Arc::new(crate::test_fixtures::fresh_store(
                ardia_state::ids::IdGen::with_launch("copy-words"),
            ));
            let app = AppCoordinator::new(
                store.clone(),
                Arc::new(ardia_engine::MockBrowserEngine::started()),
                crate::CoordinatorConfig {
                    background,
                    ..crate::CoordinatorConfig::default()
                },
            );
            let dir = tempfile::tempdir().unwrap();
            let engine = crate::sync_engine::SyncEngine::with_parts(
                dir.path(),
                true,
                store,
                Some(app.weak()),
                Box::new(crate::sync_engine::keys::FileKeyStore::new(dir.path())),
                Arc::new(crate::sync_engine::vault::PlainFolders),
                "Studio".into(),
                Default::default(),
            );
            let mut shell = Shell::new(app.clone(), super::super::ShellMode::Standalone);
            let context = ActionContext::new(engine, Arc::downgrade(&app));
            let copy = std::thread::spawn(move || {
                crate::platform::sync_actions::copy_concealed(&context, "abandon art")
            });
            while !copy.is_finished() {
                app.pump();
                for effect in app.take_effects() {
                    if let ShellEffect::Platform(effect @ PlatformEffect::CopyConcealed(_)) = effect
                    {
                        assert!(!format!("{effect:?}").contains("abandon"));
                        cx.update(|cx| effect.apply(&mut shell, cx));
                    }
                }
                std::thread::yield_now();
            }
            assert_eq!(copy.join().unwrap(), clipboard.is_some());
            let copied = cx.read_from_clipboard().and_then(|item| item.text());
            assert_eq!(copied.as_deref(), clipboard);
        }
    }
}
