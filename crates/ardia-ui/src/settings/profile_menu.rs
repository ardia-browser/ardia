use ardia_state::Action;
use gpui::{Context, Window};

use super::{SettingsWindowView, fitted_menu, profiles};

impl SettingsWindowView {
    pub(super) fn profile_menu(
        &mut self,
        profile: ardia_state::ProfileId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use crate::host::NativeMenuItem;
        let Some(found) = self.state.profile(profile.as_str()) else {
            return;
        };
        let color = Some(found.color.preset());
        let shares_top_apps =
            (!ardia_state::profile_circles::sharing_profiles(&self.state, &profile).is_empty())
                .then_some(found.share_top_apps);
        let colors = ardia_theme::ProfileColor::ALL
            .into_iter()
            .map(|c| {
                NativeMenuItem::new(&format!("color:{}", c.key()), c.spec().name, "")
                    .swatch(c.spec().swatch.to_u32() >> 8)
                    .checked(color == Some(c))
            })
            .collect();
        let is_default = self.state.settings.default_profile_id == profile.as_str();
        let hidden = found.visibility.is_hidden();
        let only = self.state.profile_order.len() <= 1;
        let items = vec![
            NativeMenuItem::new("rename", "Rename…", "pencil"),
            NativeMenuItem::new(
                "icon",
                if found.icon.is_some() {
                    "Change Icon…"
                } else {
                    "Add Icon…"
                },
                "photo",
            ),
            NativeMenuItem::new("color", "Color", "paintpalette").children(colors),
            NativeMenuItem::separator(),
        ];
        let mut items = items;
        if let Some(on) = shares_top_apps {
            items.push(
                NativeMenuItem::new("topApps", "Share Top Apps", "square.grid.2x2").checked(on),
            );
            items.push(NativeMenuItem::separator());
        }
        items.extend([
            NativeMenuItem::new("details", "Show Profile Details", "info.circle"),
            NativeMenuItem::new("default", "Make Default Profile", "star").enabled(!is_default),
            NativeMenuItem::separator(),
            NativeMenuItem::new(
                "hide",
                crate::profiles::menu::hide_title(hidden),
                if hidden { "eye" } else { "eye.slash" },
            )
            .enabled(hidden || self.state.can_hide_profile(&profile)),
            NativeMenuItem::new("delete", "Delete Profile…", "trash").enabled(!only),
        ]);
        let trigger = gpui::Bounds::new(window.mouse_position(), gpui::Size::default());
        let choice = fitted_menu::Popup::show(
            &self.popup,
            self.host.as_ref(),
            items,
            trigger,
            self.look.p,
            window,
            cx,
        );
        cx.spawn_in(window, async move |view, cx| {
            let Ok(Some(choice)) = choice.await else {
                return;
            };
            let _ = view.update_in(cx, |view, window, cx| {
                view.pick_profile_menu(profile, &choice, window, cx);
            });
        })
        .detach();
    }

    fn pick_profile_menu(
        &mut self,
        profile: ardia_state::ProfileId,
        choice: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(key) = choice.strip_prefix("color:") {
            if let Some(color) = ardia_theme::ProfileColor::ALL
                .into_iter()
                .find(|c| c.key() == key)
            {
                self.host.dispatch(Action::UpdateProfile {
                    profile,
                    patch: ardia_state::ProfilePatch {
                        color: Some(color),
                        ..ardia_state::ProfilePatch::default()
                    },
                });
            }
            return;
        }
        match choice {
            "rename" => self.open_rename(profile, window, cx),
            "details" => {
                self.profile = Some(profile);
                cx.notify();
            }
            "icon" => {
                let anchor = profiles::anchor_of(&profiles::pill_anchor_key(profile.as_str()));
                for msg in profiles::icon_picker_msgs(&profile, anchor) {
                    self.handle(msg, window, cx);
                }
            }
            "topApps" => {
                let on = self
                    .state
                    .profile(profile.as_str())
                    .is_some_and(|found| found.share_top_apps);
                self.host.dispatch(Action::UpdateProfile {
                    profile,
                    patch: ardia_state::ProfilePatch {
                        share_top_apps: Some(!on),
                        ..ardia_state::ProfilePatch::default()
                    },
                });
            }
            "default" => self.host.dispatch(crate::settings::panes::update_settings(
                ardia_state::settings::SettingsPatch::new()
                    .set("defaultProfileId", profile.to_string()),
            )),
            "hide" => {
                let hidden = self.state.profile_hidden(&profile);
                for msg in crate::profiles::menu::hide_msgs(&profile, !hidden) {
                    self.handle(msg, window, cx);
                }
            }
            "delete" => {
                self.profile = Some(profile);
                self.confirm_delete_profile(window, cx);
            }
            _ => {}
        }
    }
}
