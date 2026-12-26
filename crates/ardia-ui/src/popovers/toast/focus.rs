use ardia_state::windows::MAX_TOASTS;
use gpui::{App, FocusHandle, Window};

#[derive(Clone)]
pub struct ToastFocus {
    slots: [(Option<u64>, [FocusHandle; 2]); MAX_TOASTS],
}

impl ToastFocus {
    pub fn new(cx: &App) -> Self {
        Self {
            slots: std::array::from_fn(|_| (None, [cx.focus_handle(), cx.focus_handle()])),
        }
    }

    pub fn handles(&self) -> impl Iterator<Item = &FocusHandle> {
        self.slots.iter().flat_map(|(_, chips)| chips)
    }

    pub fn chips(&self, id: u64) -> Option<&[FocusHandle; 2]> {
        self.slots
            .iter()
            .find(|(toast, _)| *toast == Some(id))
            .map(|(_, chips)| chips)
    }

    pub fn focused(&self, window: &Window) -> Option<(Option<u64>, usize)> {
        self.slots.iter().find_map(|(toast, chips)| {
            let chip = chips.iter().position(|chip| chip.is_focused(window))?;
            Some((*toast, chip))
        })
    }

    pub fn assign(&mut self, two_buttons: &[u64]) {
        for (toast, _) in &mut self.slots {
            toast.take_if(|id| !two_buttons.contains(id));
        }
        for id in two_buttons {
            if self.chips(*id).is_none()
                && let Some((toast, _)) = self.slots.iter_mut().find(|(toast, _)| toast.is_none())
            {
                *toast = Some(*id);
            }
        }
    }

    pub fn after_tab(
        &self,
        two_buttons: &[u64],
        back: bool,
        window: &Window,
    ) -> Option<&FocusHandle> {
        let stops: Vec<&FocusHandle> = two_buttons
            .iter()
            .rev()
            .filter_map(|id| self.chips(*id))
            .flatten()
            .collect();
        let count = stops.len();
        let target = match (stops.iter().position(|stop| stop.is_focused(window)), back) {
            (Some(at), false) => (at + 1) % count,
            (Some(at), true) => (at + count - 1) % count,
            (None, back) => usize::from(back),
        };
        stops.get(target).copied()
    }
}
