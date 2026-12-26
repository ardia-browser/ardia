#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum KeyboardHolder {
    #[default]
    Ardia,
    Page,
}

#[cfg(test)]
impl super::MockUiHost {
    pub(crate) fn page_has_keyboard(&self) -> bool {
        self.recorded.lock().keyboard == KeyboardHolder::Page
    }

    pub(crate) fn give_keyboard_to(&self, holder: KeyboardHolder) {
        self.recorded.lock().keyboard = holder;
    }

    pub(crate) fn page_focus_asks(&self) -> Vec<ardia_state::TabId> {
        self.recorded.lock().page_focus_asks.clone()
    }

    pub(crate) fn toast_commands(&self) -> Vec<String> {
        self.recorded.lock().toast_commands.clone()
    }
}
