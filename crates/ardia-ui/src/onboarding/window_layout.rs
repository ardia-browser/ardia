use ardia_state::Action;
use ardia_state::model::TabLayout;

use super::OnboardingWindowView;

impl OnboardingWindowView {
    pub(super) fn apply_window_layout(&mut self, layout: TabLayout) {
        let owner = self.layout_window.take().or_else(|| self.target.clone());
        if let Some(window) = &owner
            && self.state.windows.contains_key(window)
        {
            self.host.dispatch(Action::SetTabLayout {
                window: Some(window.clone()),
                layout,
            });
        }
        if self.flow.baseline.contains_key("tabLayout") {
            self.layout_window = owner;
        }
    }
}
