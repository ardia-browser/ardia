use super::*;

impl SettingsWindowView {
    pub(super) fn confirm_shortcut_reset(&self, window: &mut Window, cx: &mut Context<Self>) {
        let count = panes::shortcut_override_count(&self.state.settings);
        if count == 0 {
            return;
        }
        let question = crate::host::Confirmation {
            title: "Reset all shortcuts?".to_owned(),
            message: crate::i18n::tf(
                "This removes all custom keyboard and mouse shortcuts ({count}), including hidden ones.",
                &[("count", &count.to_string())],
            ),
            confirm: "Reset all".to_owned(),
            destructive: true,
        };
        let answer = self.host.confirm_attached(window, cx, question);
        let host = self.host.clone();
        cx.spawn(async move |_, _| {
            if answer.await.unwrap_or(false) {
                host.dispatch(Action::UpdateSettings {
                    patch: ardia_state::settings::SettingsPatch::new()
                        .set("shortcuts", serde_json::json!({}))
                        .set("mouseShortcuts", serde_json::json!({})),
                    from_sync: false,
                });
            }
        })
        .detach();
    }

    pub(super) fn confirm_delete_profile(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(profile) = panes::selected_profile(self) else {
            return;
        };
        let Some(name) = self.state.profile(profile.as_str()).map(|p| p.name.clone()) else {
            return;
        };
        if self.state.profile_order.len() <= 1 {
            return;
        }
        let mut question = delete_profile_question_on(crate::platform::current(cx), &name);
        if self.state.settings.spaces_enabled {
            if ardia_state::profile_circles::owns_shared_data(&self.state, &profile) {
                return;
            }
            question.confirm = "Delete Space".to_owned();
            question.message = if ardia_state::profile_circles::sharing_profiles(&self.state, &profile).is_empty() {
                "This is the last Space in this profile. Its tabs and browsing data will be deleted."
            } else { "This removes the Space and its tabs. Shared browsing data stays." }.to_owned();
        }
        let answer = self.host.confirm_attached(window, cx, question);
        let host = self.host.clone();
        cx.spawn(async move |_, _| {
            if answer.await.unwrap_or(false) {
                host.dispatch(Action::DeleteProfile { profile });
            }
        })
        .detach();
    }
}
