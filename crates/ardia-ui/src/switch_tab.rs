use ardia_state::{Action, BrowserState, TabId, WindowId};

use crate::host::UiHost;

pub fn window_to_bring_forward(state: &BrowserState, tab: &TabId) -> Option<WindowId> {
    let window = &state.tab(tab.as_str())?.window_id;
    let browser = state
        .window(window.as_str())
        .is_some_and(|w| w.kind.has_tabs());
    (browser && state.focus_order.first() != Some(window)).then(|| window.clone())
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

pub fn blank_to_discard_on_switch(
    state: &BrowserState,
    window: &WindowId,
    tab: &TabId,
) -> Option<TabId> {
    if state.shown_peek(window.as_str()).is_some() {
        return None;
    }
    let active = state.active_tab(window.as_str())?;
    state
        .fresh_tab_returns_to(active.id.as_str(), tab.as_str())
        .then(|| active.id.clone())
}

pub fn blank_discard_landed(
    state: &BrowserState,
    window: &WindowId,
    blank: &TabId,
    target: &TabId,
) -> bool {
    state.tab(blank.as_str()).is_none()
        && state
            .active_tab(window.as_str())
            .is_some_and(|active| active.id == *target)
}

pub fn switch_from_bar(
    host: &dyn UiHost,
    window: &WindowId,
    tab: TabId,
    mut dispatch: impl FnMut(Action),
) {
    let snapshot = host.store().snapshot();
    if let Some(blank) = blank_to_discard_on_switch(&snapshot, window, &tab) {
        host.cancel_late_new_tab_home(&blank);
        dispatch(Action::CancelFreshTab {
            tab: blank.clone(),
            previous: tab.clone(),
        });
        if blank_discard_landed(&host.store().snapshot(), window, &blank, &tab) {
            ardia_telemetry::counts::count("switch_to_tab_discards_blank_tab");
            return;
        }
        ardia_telemetry::counts::count("switch_to_tab_blank_tab_discards_refused");
    }
    let forward = window_to_bring_forward(&host.store().snapshot(), &tab);
    dispatch(Action::ActivateTab { tab });
    bring_forward(host, forward);
}
