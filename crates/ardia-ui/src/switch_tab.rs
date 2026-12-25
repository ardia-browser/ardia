use ardia_state::{Action, BrowserState, TabId, WindowId};

use crate::host::UiHost;

pub fn window_to_bring_forward(state: &BrowserState, tab: &TabId) -> Option<WindowId> {
    let window = &state.tab(tab.as_str())?.window_id;
    let browser = state
        .window(window.as_str())
        .is_some_and(|w| w.kind.has_tabs());
    (browser && state.focus_order.first() != Some(window)).then(|| window.clone())
}

pub fn tab_in_window(state: &BrowserState, tab: &TabId, window: &WindowId) -> TabId {
    let Some(selected) = state.tab(tab.as_str()) else {
        return tab.clone();
    };
    if selected.window_id == *window {
        return tab.clone();
    }
    state
        .tabs
        .values()
        .find(|candidate| {
            candidate.window_id == *window && candidate.pin_key() == selected.pin_key()
        })
        .map_or_else(|| tab.clone(), |candidate| candidate.id.clone())
}

pub fn bring_forward(host: &dyn UiHost, window: Option<WindowId>) {
    let Some(window) = window else {
        return;
    };
    ardia_telemetry::counts::count("tab_switches_to_other_windows");
    host.dispatch(Action::FocusWindow {
        window: window.clone(),
    });
    host.raise_window(window);
}

pub fn switch_to_tab(host: &dyn UiHost, tab: TabId) {
    let window = window_to_bring_forward(&host.store().snapshot(), &tab);
    host.dispatch(Action::ActivateTab { tab });
    bring_forward(host, window);
}
