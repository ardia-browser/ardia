use super::*;

impl SettingsWindowView {
    pub(super) fn confirm_spaces_change(
        &self,
        enabled: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let host = self.host.clone();
        let state = host.store().snapshot();
        if state.settings.spaces_enabled == enabled {
            return;
        }
        let generation = state.spaces_generation;
        let (title, message, confirm) = if enabled {
            (
                "Enable Spaces?",
                "Each Profile will become a Space. Update Ardia on every device first. Older versions may show stale data, and their changes won’t sync while Spaces is on.",
                "Enable Spaces",
            )
        } else {
            (
                "Disable Spaces?",
                "Each Space will become a Profile on all synced devices. Profiles that share browsing data will stay linked.",
                "Disable Spaces",
            )
        };
        let answer = host.confirm_attached(
            window,
            cx,
            crate::host::Confirmation {
                title: crate::i18n::t(title).to_string(),
                message: crate::i18n::t(message).to_string(),
                confirm: crate::i18n::t(confirm).to_string(),
                destructive: false,
            },
        );
        cx.spawn(async move |_, _| {
            if answer.await.unwrap_or(false) {
                let current = host.store().snapshot();
                if current.settings.spaces_enabled != enabled
                    && current.spaces_generation == generation
                {
                    host.dispatch(panes::update_settings(
                        state::settings::SettingsPatch::new().set("spacesEnabled", enabled),
                    ));
                }
            }
        })
        .detach();
    }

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
                    patch: state::settings::SettingsPatch::new()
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
        let spaces = self.state.settings.spaces_enabled;
        if spaces && !state::profile_circles::can_delete_space(&self.state, &profile) {
            return;
        }
        let generation = self.state.spaces_generation;
        let deleted = self.host.data_deleted_with(&profile);
        let platform = crate::platform::current(cx);
        let host = self.host.clone();
        cx.spawn_in(window, async move |_, cx| {
            let Ok(deleted) = deleted.await else {
                return;
            };
            if host.store().snapshot().spaces_generation != generation {
                return;
            }
            let mut question = delete_profile_question_on(platform, &name, deleted);
            if spaces {
                question.confirm = crate::i18n::t("Delete Space").to_owned();
                question.message = crate::i18n::t(
                    "This removes the Space and its tabs. Shared browsing data stays.",
                )
                .to_owned();
            }
            let asked = cx.update(|window, cx| host.confirm_attached(window, cx, question));
            let Ok(answer) = asked else { return };
            if !answer.await.unwrap_or(false) {
                return;
            }
            let current = host.store().snapshot();
            if current.spaces_generation == generation
                && (!spaces || state::profile_circles::can_delete_space(&current, &profile))
            {
                host.dispatch(if spaces {
                    Action::DeleteSpace(profile)
                } else {
                    Action::DeleteProfile { profile }
                });
            }
        })
        .detach();
    }
}
