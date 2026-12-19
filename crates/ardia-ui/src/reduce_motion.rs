use ardia_state::settings::ReduceMotion;

#[derive(Clone, Copy, Default)]
struct MotionPreference {
    setting: ReduceMotion,
    system: bool,
}

impl gpui::Global for MotionPreference {}

impl MotionPreference {
    fn current(cx: &gpui::App) -> Self {
        cx.try_global::<Self>().copied().unwrap_or_default()
    }

    fn apply(self, cx: &mut gpui::App) {
        cx.set_global(self);
        cx.set_reduce_motion(match self.setting {
            ReduceMotion::System => self.system,
            ReduceMotion::On => true,
            ReduceMotion::Off => false,
        });
    }
}

pub fn set_system_reduce_motion(on: bool, cx: &mut gpui::App) {
    let mut motion = MotionPreference::current(cx);
    motion.system = on;
    motion.apply(cx);
}

pub fn set_reduce_motion_setting(setting: ReduceMotion, cx: &mut gpui::App) {
    let mut motion = MotionPreference::current(cx);
    if motion.setting == setting {
        return;
    }
    motion.setting = setting;
    motion.apply(cx);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[gpui::test]
    fn reduce_motion_restores_the_latest_system_value(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            cx.set_reduce_motion(true);
            set_reduce_motion_setting(ReduceMotion::System, cx);
            assert!(cx.reduce_motion());
            set_system_reduce_motion(false, cx);
            assert!(!cx.reduce_motion());
            set_reduce_motion_setting(ReduceMotion::On, cx);
            assert!(cx.reduce_motion());
            set_reduce_motion_setting(ReduceMotion::Off, cx);
            set_system_reduce_motion(true, cx);
            assert!(!cx.reduce_motion());
            set_reduce_motion_setting(ReduceMotion::System, cx);
            assert!(cx.reduce_motion());
        });
    }
}
