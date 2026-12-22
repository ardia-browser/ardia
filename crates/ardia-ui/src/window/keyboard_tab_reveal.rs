use crate::window::browser_window::BrowserWindowView;
use gpui::Window;

pub(super) fn active(view: &BrowserWindowView, window: &mut Window) {
    if !view.state.settings.reveal_keyboard_tab {
        return;
    }
    let Some(tab) = view.state.active_tab(view.window_id.as_str()) else {
        return;
    };
    let window_id = view.window_id.clone();
    let tab_id = tab.id.clone();
    let store = std::sync::Arc::clone(view.host.store());
    window.on_next_frame(move |window, _| {
        window.on_next_frame(move |window, _| {
            let state = store.snapshot();
            if !state.settings.reveal_keyboard_tab
                || state
                    .active_tab(window_id.as_str())
                    .is_none_or(|active| active.id != tab_id)
            {
                return;
            }
            let Some(target) = state.tab(tab_id.as_str()) else {
                return;
            };
            let key = format!("{window_id}:{}", target.profile_id);
            let scroll = crate::sidebar::scroll_edge::handle(&key);
            crate::sidebar::selected_pill::reveal(&scroll, window_id.as_str(), &tab_id);
            window.refresh();
        });
    });
}
