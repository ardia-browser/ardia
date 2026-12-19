use super::*;

impl BrowserWindowView {
    pub(super) fn close_switcher_row(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = crate::sidebar::tab_switcher::row_to_close(self.window_id.as_str()) else {
            return;
        };
        if self.state.split_of(tab.as_str()).is_some() {
            ardia_telemetry::counts::count("split_pane_closes");
        }
        let leaves_empty = self.state.leaves_empty_window(&tab);
        self.dispatch(
            Action::CloseTabs {
                tabs: vec![tab.clone()],
                last_closes_window: !leaves_empty,
            },
            window,
            cx,
        );
        crate::sidebar::tab_switcher::note_row_closed(&self.state, self.window_id.as_str(), &tab);
    }

    pub(super) fn open_internal(
        &mut self,
        kind: PageKind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match plan_open(&self.state, &self.window_id, kind) {
            OpenPlan::Activate(tab) => self.dispatch(Action::ActivateTab { tab }, window, cx),
            OpenPlan::NavigateIn(_) => self.open_input(kind.page().url(), false, window, cx),
            OpenPlan::NewTab => self.open_input(kind.page().url(), true, window, cx),
        }
    }
}
