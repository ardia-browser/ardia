use gpui::{AnyElement, Context, Window};

use super::flow::{Flow, Step};
use super::{OnboardingWindowView, parts};
use crate::host::{OnboardingRecord, OnboardingSystemChoice, UiHost, UtilityWindowKind};

fn main_target(
    host: &dyn UiHost,
    preferred: Option<&ardia_state::WindowId>,
) -> Option<ardia_state::WindowId> {
    let state = host.store().snapshot();
    preferred
        .filter(|target| {
            state
                .window(target.as_str())
                .is_some_and(|window| window.kind == ardia_state::windows::WindowKind::Main)
        })
        .cloned()
        .or_else(|| {
            state
                .windows
                .values()
                .find(|window| window.kind == ardia_state::windows::WindowKind::Main)
                .map(|window| window.id.clone())
        })
}

pub(super) fn finish_intro_skip(host: &dyn UiHost) {
    host.save_onboarding(record(&Flow::new()));
    if let Some(target) = main_target(host, None) {
        host.raise_window(target);
    } else {
        host.open_home_window(None);
    }
}

#[derive(Clone, Copy)]
pub(super) enum LeaveReason {
    Finish,
    Skip,
    Tour,
}

pub(super) fn record(flow: &Flow) -> OnboardingRecord {
    OnboardingRecord {
        mode: flow.mode,
        completed: true,
        step: Some(flow.step.key().to_owned()),
        source: flow.source.map(|source| source.key().to_owned()),
        preset: Some(flow.preset.key().to_owned()),
    }
}

impl OnboardingWindowView {
    pub(super) fn skip_setup_action(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let click = self.listen(cx, |this, _, cx| this.skip_setup(cx));
        parts::secondary_button(
            "onboarding-skip-setup",
            "Skip setup",
            false,
            &self.ink(),
            click,
        )
    }

    pub(super) fn skip_setup(&mut self, cx: &mut Context<Self>) {
        if self.flow.redo || self.leaving.is_some() {
            return;
        }
        let target = main_target(&*self.host, self.target.as_ref()).or_else(|| {
            self.host.open_home_window(None);
            main_target(&*self.host, None)
        });
        self.target = target;
        if self.flow.step == Step::Source && self.flow.source.is_some() {
            let effects = self.flow.source_patch(&self.context());
            self.apply(super::flow::split_layout(effects, false));
        }
        self.apply(super::flow::split_layout(self.flow.draft.clone(), false));
        if let Some(pins) = self.flow.extras.pins.clone() {
            self.pin_sites(&pins);
        }
        let extras = &self.flow.extras;
        if extras.set_default.is_some()
            || extras.trial.is_some()
            || extras.dock.is_some()
            || extras.login.is_some()
        {
            let set_default = extras.set_default.unwrap_or(false);
            let trial = extras.trial.unwrap_or(false);
            let wants_default = !self.system.is_default && (set_default || trial);
            self.host.apply_onboarding_system(OnboardingSystemChoice {
                set_default: wants_default,
                trial: wants_default && !set_default,
                login: extras.login,
                dock: extras.dock.unwrap_or(false)
                    && self.system.dock_available
                    && !self.system.in_dock,
            });
        }
        if let Some(icon) = self.flow.extras.app_icon.clone() {
            self.host.set_app_icon(icon);
        }
        let now = crate::sidebar::motion_clock::now();
        self.host
            .intro_music(crate::host::IntroMusicCommand::Stop { fade: 0.35 });
        self.host.save_onboarding(record(&self.flow));
        self.leaving = Some((now, LeaveReason::Skip));
        self.overlay.leave(now);
        cx.notify();
    }

    pub(super) fn dismiss(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.leaving.map(|(_, reason)| reason) {
            Some(LeaveReason::Tour) => {
                if let Some(target) = self.target.clone() {
                    let keys = crate::keybindings::hint(&self.state, "toggleSidebar");
                    super::tour::start(target, keys, cx);
                }
            }
            Some(LeaveReason::Skip) => {
                let target = main_target(&*self.host, self.target.as_ref());
                if let Some(target) = target {
                    self.host.raise_window(target);
                } else {
                    self.host.open_home_window(None);
                }
            }
            _ if self.flow.redo => {
                crate::settings::request_pane(crate::settings::rows::Pane::General, cx);
                self.host.open_utility_window(UtilityWindowKind::Settings);
            }
            _ => {}
        }
        window.remove_window();
    }
}
