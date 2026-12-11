use std::collections::HashMap;
use std::sync::Arc;

use ardia_engine::{
    BrowserEngine, EngineTabId, EngineWindowId, ExtensionWindowState, WindowCommand,
};
use ardia_state::windows::BrowserWindow;
use ardia_state::{BrowserState, TabId, WindowId};

use crate::coordinator::AppCoordinator;
use crate::maps::BiMap;

#[derive(Clone, Debug, PartialEq, Eq)]
struct ExtensionWindow {
    engine_window: EngineWindowId,
    tabs: Vec<EngineTabId>,
    focused: bool,
    state: ExtensionWindowState,
}

struct PendingDone {
    request: String,
    awaits: Option<ExtensionWindowState>,
}

#[derive(Default)]
pub struct ExtensionWindows {
    sent: HashMap<WindowId, ExtensionWindow>,
    looks: HashMap<WindowId, ExtensionWindowState>,
    wanted_looks: HashMap<WindowId, ExtensionWindowState>,
    done: HashMap<WindowId, Vec<PendingDone>>,
    pub(crate) applying: bool,
    pub(crate) placements: HashMap<EngineTabId, Option<EngineTabId>>,
}

fn engine_tab_order(
    state: &BrowserState,
    window: &BrowserWindow,
    engine_tabs: &BiMap<TabId, EngineTabId>,
) -> Vec<EngineTabId> {
    let (pinned, rest): (Vec<_>, Vec<_>) = window
        .tab_ids
        .iter()
        .filter_map(|id| state.tab(id.as_str()))
        .filter(|tab| tab.window_id == window.id)
        .partition(|tab| tab.is_pinned());
    pinned
        .into_iter()
        .chain(rest)
        .filter_map(|tab| engine_tabs.by_left(&tab.id).copied())
        .collect()
}

fn saved_look(window: &BrowserWindow) -> ExtensionWindowState {
    if window.is_full_screen() {
        ExtensionWindowState::Fullscreen
    } else if window.maximized {
        ExtensionWindowState::Maximized
    } else {
        ExtensionWindowState::Normal
    }
}

impl AppCoordinator {
    pub(crate) fn presents_extension_windows(&self) -> bool {
        self.engine()
            .is_some_and(|engine| engine.is_started() && engine.presents_extension_windows())
    }

    pub(crate) fn follow_window_looks(&self, looks: HashMap<WindowId, ExtensionWindowState>) {
        let changed = {
            let mut bridge = self.bridge.lock();
            let mut next = bridge.extension_windows.looks.clone();
            next.retain(|window, _| bridge.gpui.contains_key(window));
            next.extend(looks);
            let changed = bridge.extension_windows.looks != next;
            bridge.extension_windows.looks = next;
            changed
        };
        if changed {
            self.sync_extension_windows_now();
        }
    }

    pub(crate) fn note_extension_request_done(
        &self,
        window: &WindowId,
        request: &str,
        awaits: Option<ExtensionWindowState>,
    ) {
        self.bridge
            .lock()
            .extension_windows
            .done
            .entry(window.clone())
            .or_default()
            .push(PendingDone {
                request: request.to_owned(),
                awaits,
            });
    }

    pub(crate) fn want_window_look(&self, window: &WindowId, look: ExtensionWindowState) {
        self.bridge
            .lock()
            .extension_windows
            .wanted_looks
            .insert(window.clone(), look);
    }

    pub(crate) fn take_wanted_looks<'a>(
        &self,
        shown: impl Iterator<Item = &'a WindowId>,
    ) -> Vec<(WindowId, ExtensionWindowState)> {
        let mut bridge = self.bridge.lock();
        let wanted = &mut bridge.extension_windows.wanted_looks;
        shown
            .filter_map(|window| wanted.remove(window).map(|look| (window.clone(), look)))
            .collect()
    }

    pub(crate) fn fail_extension_request(
        &self,
        engine: &dyn BrowserEngine,
        request: &str,
        error: &str,
    ) {
        ardia_telemetry::counts::count("extension_window_requests_failed");
        let messenger = {
            let bridge = self.bridge.lock();
            let live = bridge
                .windows
                .iter()
                .map(|(_, engine_window)| *engine_window)
                .filter(|engine_window| !bridge.closing_windows.contains_key(engine_window))
                .min();
            live.or_else(|| bridge.windows.iter().map(|(_, window)| *window).min())
        };
        let Some(messenger) = messenger else {
            log::debug!("extension request {request} failed with no window to say so: {error}");
            return;
        };
        log::info!("an extension's window request failed: {error}");
        if let Err(problem) = engine.window_command(
            messenger,
            WindowCommand::ExtensionRequestFailed {
                request: request.to_owned(),
                error: error.to_owned(),
            },
        ) {
            log::debug!("extension request {request}'s failure wasn't delivered: {problem}");
        }
    }

    pub(crate) fn sync_extension_windows_now(&self) {
        let Some(engine) = self.engine() else {
            return;
        };
        if !engine.is_started() || self.is_shutting_down() {
            return;
        }
        let state = self.store().snapshot();
        self.sync_extension_windows(&state, &engine);
    }

    fn extension_focused_window(&self, state: &BrowserState) -> Option<WindowId> {
        let platform = self.platform_focus_window();
        if platform.is_none() && !self.has_key_utility() {
            return None;
        }
        platform
            .filter(|id| {
                state
                    .window(id.as_str())
                    .is_some_and(|window| window.kind.has_tabs())
            })
            .or_else(|| crate::menu_bridge::focused_window(state))
    }

    pub(crate) fn sync_extension_windows(
        &self,
        state: &BrowserState,
        engine: &Arc<dyn BrowserEngine>,
    ) {
        if !engine.presents_extension_windows() || self.bridge.lock().extension_windows.applying {
            return;
        }
        let focused = self.extension_focused_window(state);
        let mut orphaned: Vec<String> = Vec::new();
        let mut changed: Vec<(WindowId, ExtensionWindow, Vec<String>)> = {
            let mut bridge = self.bridge.lock();
            let attached: Vec<WindowId> = bridge.windows.lefts();
            bridge
                .extension_windows
                .sent
                .retain(|window, _| attached.contains(window));
            let gone: Vec<WindowId> = bridge
                .extension_windows
                .done
                .keys()
                .filter(|window| state.window(window.as_str()).is_none())
                .cloned()
                .collect();
            for window in gone {
                if let Some(pending) = bridge.extension_windows.done.remove(&window) {
                    orphaned.extend(pending.into_iter().map(|done| done.request));
                }
            }
            bridge
                .windows
                .iter()
                .filter(|(_, engine_window)| !bridge.closing_windows.contains_key(engine_window))
                .filter_map(|(id, engine_window)| {
                    let window = state
                        .window(id.as_str())
                        .filter(|window| window.kind.has_tabs())?;
                    let wanted = ExtensionWindow {
                        engine_window: *engine_window,
                        tabs: engine_tab_order(state, window, &bridge.tabs),
                        focused: focused.as_ref() == Some(id),
                        state: bridge
                            .extension_windows
                            .looks
                            .get(id)
                            .copied()
                            .unwrap_or_else(|| saved_look(window)),
                    };
                    let done: Vec<String> = bridge
                        .extension_windows
                        .done
                        .get(id)
                        .into_iter()
                        .flatten()
                        .filter(|pending| pending.awaits.is_none_or(|look| look == wanted.state))
                        .map(|pending| pending.request.clone())
                        .collect();
                    (bridge.extension_windows.sent.get(id) != Some(&wanted) || !done.is_empty())
                        .then(|| (id.clone(), wanted, done))
                })
                .collect()
        };
        for request in orphaned {
            self.fail_extension_request(engine.as_ref(), &request, "the window closed");
        }
        changed.sort_by_key(|(_, wanted, done)| (!done.is_empty(), !wanted.focused));
        for (window, wanted, done) in changed {
            let sent = engine.window_command(
                wanted.engine_window,
                WindowCommand::ExtensionWindow {
                    tabs: wanted.tabs.clone(),
                    focused: wanted.focused,
                    state: wanted.state,
                    done: done.clone(),
                },
            );
            match sent {
                Ok(()) => {
                    ardia_telemetry::counts::count("extension_windows_synced");
                    let mut bridge = self.bridge.lock();
                    if let Some(pending) = bridge.extension_windows.done.get_mut(&window) {
                        pending.retain(|waiting| !done.contains(&waiting.request));
                        if pending.is_empty() {
                            bridge.extension_windows.done.remove(&window);
                        }
                    }
                    bridge.extension_windows.sent.insert(window, wanted);
                }
                Err(problem) => {
                    ardia_telemetry::counts::count("extension_window_sync_failures");
                    log::debug!("{window} wasn't described to extensions: {problem}");
                }
            }
        }
    }

    pub(crate) fn announce_extension_window_closing(
        &self,
        window: &WindowId,
        engine_window: EngineWindowId,
        engine: &dyn BrowserEngine,
    ) {
        self.bridge.lock().extension_windows.sent.remove(window);
        if !engine.presents_extension_windows() {
            return;
        }
        if let Err(problem) =
            engine.window_command(engine_window, WindowCommand::ExtensionWindowClosing)
        {
            log::debug!("{window}'s closing wasn't told to extensions: {problem}");
        }
    }

    pub(crate) fn announce_vanished_extension_windows(
        &self,
        state: &BrowserState,
        engine: &Arc<dyn BrowserEngine>,
    ) {
        if !engine.presents_extension_windows() {
            return;
        }
        let vanishing: Vec<(WindowId, EngineWindowId)> = {
            let bridge = self.bridge.lock();
            bridge
                .windows
                .iter()
                .filter(|(window, engine_window)| {
                    state.window(window.as_str()).is_none()
                        && !bridge.closing_windows.contains_key(engine_window)
                })
                .map(|(window, engine_window)| (window.clone(), *engine_window))
                .collect()
        };
        for (window, engine_window) in vanishing {
            self.announce_extension_window_closing(&window, engine_window, engine.as_ref());
        }
    }
}

#[cfg(test)]
#[path = "extension_windows_tests.rs"]
pub(crate) mod tests;
