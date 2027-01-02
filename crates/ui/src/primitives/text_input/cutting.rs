use gpui::{App, Context, Global, Window};

use super::{Cut, CutSelected, TextInput};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
enum ShiftDelete {
    #[default]
    NothingSelected,
    Kept,
    Cut,
}

impl Global for ShiftDelete {}

impl ShiftDelete {
    fn takes(&mut self, repeats: bool, cut: impl FnOnce() -> Self) -> bool {
        if !repeats {
            *self = Self::NothingSelected;
        }
        if *self != Self::Cut {
            *self = cut().max(*self);
        }
        *self != Self::NothingSelected
    }
}

pub(super) fn note_cut(cx: &mut App) {
    cx.set_global(ShiftDelete::Cut);
}

impl TextInput {
    fn cut_for_shift_delete(&mut self, window: &mut Window, cx: &mut Context<Self>) -> ShiftDelete {
        if self.has_completion() || self.options.secure || self.selection.is_empty() {
            return ShiftDelete::NothingSelected;
        }
        cx.set_global(ShiftDelete::Kept);
        self.cut(&Cut, window, cx);
        *cx.default_global()
    }

    pub(super) fn cut_selected(
        &mut self,
        _: &CutSelected,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut held = *cx.default_global::<ShiftDelete>();
        let taken = held.takes(gpui::key_repeats(), || {
            self.cut_for_shift_delete(window, cx)
        });
        cx.set_global(held);
        if !taken {
            cx.propagate();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::ShiftDelete::{self, Cut, Kept, NothingSelected};

    #[test]
    fn a_hold_cuts_once_and_never_passes_on_after_a_selection_in_every_order_of_steps() {
        const LENGTH: u32 = 5;
        let steps = [false, true]
            .map(|repeats| [NothingSelected, Kept, Cut].map(|finds| (repeats, finds)))
            .concat();
        for plan in 0..steps.len().pow(LENGTH) {
            let mut key = ShiftDelete::default();
            let mut hold: Vec<ShiftDelete> = Vec::new();
            for at in 0..LENGTH {
                let (repeats, finds) = steps[plan / steps.len().pow(at) % steps.len()];
                if !repeats {
                    hold.clear();
                }
                let already_cut = hold.contains(&Cut);
                hold.push(finds);
                let mut tried = false;
                let taken = key.takes(repeats, || {
                    tried = true;
                    finds
                });
                assert_eq!(tried, !already_cut, "plan {plan}, step {at}: {hold:?}");
                let found = hold.iter().any(|step| *step != NothingSelected);
                assert_eq!(taken, found, "plan {plan}, step {at}: {hold:?}");
            }
        }
    }
}
