use super::{RunCommand, RunReservedCommand, SWITCHER_BACKWARD, SWITCHER_FORWARD};
use gpui::{App, KeyBinding, SharedString};

fn binding_for(
    keystroke: &gpui::Keystroke,
    contexts: &[gpui::KeyContext],
    cx: &App,
) -> Option<KeyBinding> {
    cx.key_bindings()
        .borrow()
        .bindings_for_input(std::slice::from_ref(keystroke), contexts)
        .0
        .into_iter()
        .next()
}

pub(crate) fn is_switcher_shortcut(event: &gpui::KeystrokeEvent, cx: &App) -> bool {
    let Some(binding) = binding_for(&event.keystroke, &event.context_stack, cx) else {
        return false;
    };
    let action = binding.action().as_any();
    let id = action
        .downcast_ref::<RunReservedCommand>()
        .map(|run| &run.id)
        .or_else(|| action.downcast_ref::<RunCommand>().map(|run| &run.id));
    matches!(
        id.map(|id| id.as_ref()),
        Some(SWITCHER_FORWARD | SWITCHER_BACKWARD)
    )
}

pub fn reserved_command_for(
    keystroke: &gpui::Keystroke,
    contexts: &[gpui::KeyContext],
    cx: &App,
) -> Option<SharedString> {
    binding_for(keystroke, contexts, cx)?
        .action()
        .as_any()
        .downcast_ref::<RunReservedCommand>()
        .map(|run| run.id.clone())
}
