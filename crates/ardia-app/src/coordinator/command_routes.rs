use ardia_ui::host_data::HostTopics;

use super::AppCoordinator;

impl AppCoordinator {
    pub(super) fn route_extension_command(&self, command: ardia_ui::host::ExtensionCommand) {
        use ardia_ui::host::ExtensionCommand;
        match command {
            ExtensionCommand::ExecuteAction { tab, extension_id } => {
                self.run_extension_action(&tab, &extension_id);
            }
            ExtensionCommand::SetPinned {
                window,
                extension_id,
                pinned,
            } => self.pin_extension(&window, &extension_id, pinned),
            ExtensionCommand::ClosePopup(window) => self.close_popup(&window),
            ExtensionCommand::Remove {
                window,
                extension_id,
            } => self.uninstall_extension(&window, &extension_id),
            ExtensionCommand::Move {
                window,
                extension_id,
                to,
            } => self.reorder_extension(&window, &extension_id, to),
            ExtensionCommand::ToggleSidePanel {
                window,
                extension_id,
            } => self.flip_side_panel(&window, &extension_id),
            ExtensionCommand::CloseSidePanel(window) => self.close_side_panel_on_tab(&window),
            ExtensionCommand::ResolveInstall {
                request_id,
                accepted,
            } => self.answer_install(&request_id, accepted),
            ExtensionCommand::SetPinDialog { window, open } => {
                let changed = {
                    let mut bridge = self.bridge.lock();
                    if open {
                        bridge.pin_dialogs.insert(window)
                    } else {
                        bridge.pin_dialogs.remove(&window)
                    }
                };
                if changed {
                    self.signal.emit(HostTopics::EXTENSIONS);
                }
            }
            ExtensionCommand::InstallCrx { window, path } => {
                self.install_dropped_crx(&window, &path);
            }
        }
    }

    pub(super) fn route_cast_command(&self, command: ardia_ui::host::CastCommand) {
        use ardia_ui::host::CastCommand;
        match command {
            CastCommand::Show(tab) => {
                self.with_engine_tab(&tab, "cast", |engine, id| {
                    engine.show_cast_dialog(id).map(|_| ())
                });
            }
            CastCommand::Start { tab, device } => self.cast_to(&tab, &device),
            CastCommand::Stop { tab, device } => self.stop_cast(&tab, &device),
            CastCommand::Source { tab, screen } => self.choose_cast_source(&tab, screen),
            CastCommand::StopRoute(route_id) => {
                let Some(engine) = self.engine() else {
                    return;
                };
                if let Err(problem) =
                    engine.global(ardia_engine::GlobalCommand::TerminateCastRoute {
                        route_id: route_id.clone(),
                    })
                {
                    log::warn!("casting to {route_id} didn't stop: {problem}");
                }
            }
        }
    }
}
