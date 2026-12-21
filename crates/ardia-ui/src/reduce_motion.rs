use ardia_state::settings::ReduceMotion;
use gpui::{App, Global};

#[derive(Clone, Copy, Default)]
struct Preference {
    setting: ReduceMotion,
    system: bool,
}

impl Global for Preference {}

fn current(cx: &App) -> Preference {
    cx.try_global().copied().unwrap_or_default()
}

fn apply(preference: Preference, cx: &mut App) {
    cx.set_global(preference);
    cx.set_reduce_motion(match preference.setting {
        ReduceMotion::System => preference.system,
        ReduceMotion::On => true,
        ReduceMotion::Off => false,
    });
}

pub fn set_system(system: bool, cx: &mut App) {
    let setting = current(cx).setting;
    apply(Preference { setting, system }, cx);
}

pub fn follow(setting: ReduceMotion, cx: &mut App) {
    let preference = current(cx);
    if preference.setting != setting {
        let system = preference.system;
        apply(Preference { setting, system }, cx);
    }
}
