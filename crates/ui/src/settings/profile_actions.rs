use super::*;
use crate::i18n::{t, tf};
use state::{
    ProfileId,
    profile_circles::{
        Destination, available_profile, data_of, local_name, representative, spaces_for,
    },
    settings::SettingsPatch,
};

pub(super) enum ProfileEdit {
    Name(ProfileId),
    LocalName(String),
    Create,
    Move(ProfileId),
}

pub(super) fn menu_titles(spaces: bool) -> (&'static str, &'static str, &'static str) {
    if spaces {
        ("Show Space Details", "Make Default Space", "Delete Space…")
    } else {
        (
            "Show Profile Details",
            "Make Default Profile",
            "Delete Profile…",
        )
    }
}

fn identity_question(name: &str, names: &str, delete: bool) -> crate::host::Confirmation {
    let (title, confirm) = if delete {
        ("Delete “{name}”?", "Delete Profile")
    } else {
        ("Reset “{name}”?", "Reset Profile")
    };
    let message = match (delete, names.is_empty()) {
        (true, true) => t("Permanently delete this profile and its browsing data?").to_owned(),
        (true, false) => tf(
            "Permanently delete this profile, its browsing data, and these Spaces and their tabs? {names}",
            &[("names", names)],
        ),
        (false, _) => tf(
            "Clear history, cookies and site data for {names}? You’ll be signed out. Tabs, bookmarks, saved passwords and extensions stay.",
            &[("names", if names.is_empty() { name } else { names })],
        ),
    };
    crate::host::Confirmation {
        title: tf(title, &[("name", name)]),
        message,
        confirm: t(confirm).to_owned(),
        destructive: true,
    }
}

impl SettingsWindowView {
    pub(super) fn pick_profile(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.pane == Pane::Profiles && available_profile(&self.state, id) {
            self.identity = Some(id.into());
            self.profile = representative(&self.state, id);
        } else if self.state.profile(id).is_some() {
            self.identity = None;
            self.profile = Some(ProfileId::new(id));
        }
        cx.notify();
    }

    pub(super) fn selected_identity(&self) -> Option<String> {
        self.identity
            .clone()
            .filter(|id| available_profile(&self.state, id))
            .or_else(|| data_of(&self.state, &panes::selected_profile(self)?).map(str::to_owned))
    }

    pub(super) fn set_profile_icon(&self, owner: String, icon: Option<String>) {
        let state = self.host.store().snapshot();
        if !available_profile(&state, &owner) {
            return;
        }
        let mut icons = state.settings.local_profile_icons.clone();
        if let Some(icon) = icon {
            icons.insert(owner, icon);
        } else {
            icons.shift_remove(&owner);
        }
        let patch = SettingsPatch::new().set("localProfileIcons", icons);
        self.host.dispatch(panes::update_settings(patch));
    }

    pub(super) fn open_rename(
        &mut self,
        edit: ProfileEdit,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let name = match &edit {
            ProfileEdit::Name(id) => {
                let Some(profile) = self.state.profiles.get(id) else {
                    return;
                };
                profile.name.clone()
            }
            ProfileEdit::LocalName(owner) => local_name(&self.state, owner),
            ProfileEdit::Create | ProfileEdit::Move(_) => String::new(),
        };
        self.rename_sheet = Some(edit);
        self.rename_input
            .update(cx, |input, cx| input.set_text(name, true, cx));
        cx.defer_in(window, |view, window, cx| {
            crate::primitives::text_input::focus_input(&view.rename_input, window, cx);
        });
        cx.notify();
    }

    pub(super) fn identity_command(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.state.settings.spaces_enabled {
            return false;
        }
        let edit = match id {
            "settings:resetIdentity" | "settings:deleteIdentity" => {
                self.confirm_identity_change(id == "settings:deleteIdentity", window, cx);
                return true;
            }
            "settings:renameIdentity" => {
                let Some(owner) = self.selected_identity() else {
                    return false;
                };
                ProfileEdit::LocalName(owner)
            }
            "settings:createIdentity" => ProfileEdit::Create,
            "settings:createIdentityHere" => {
                let Some(profile) = panes::selected_profile(self) else {
                    return false;
                };
                ProfileEdit::Move(profile)
            }
            _ => return false,
        };
        self.open_rename(edit, window, cx);
        true
    }

    fn confirm_identity_change(&self, delete: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(owner) = self.selected_identity() else {
            return;
        };
        let name = local_name(&self.state, &owner);
        let mut spaces = spaces_for(&self.state, &owner);
        if delete && spaces.len() >= self.state.profiles.len() {
            return;
        }
        let names = spaces
            .iter()
            .map(|id| self.state.profiles[id].name.clone())
            .collect::<Vec<_>>()
            .join(", ");
        let generation = self.state.spaces_generation;
        let question = identity_question(&name, &names, delete);
        let answer = self.host.confirm_attached(window, cx, question);
        let host = self.host.clone();
        cx.spawn_in(window, async move |_, cx| {
            if !answer.await.unwrap_or(false) {
                return;
            }
            let state = host.store().snapshot();
            if state.spaces_generation != generation
                || !available_profile(&state, &owner)
                || spaces_for(&state, &owner) != spaces
                || delete && spaces.len() >= state.profiles.len()
            {
                return;
            }
            if delete {
                if spaces.is_empty() {
                    host.dispatch(Action::DeleteDataProfile(owner));
                    return;
                }
                spaces.sort_by_key(|id| id.as_str() == owner);
                for profile in spaces {
                    host.dispatch(Action::DeleteProfile { profile });
                }
            } else {
                let request = crate::host::ClearBrowsingData {
                    history: true,
                    site_data: true,
                    since: None,
                    started_at: state::store::now_ms(),
                };
                let cleared = match spaces.first() {
                    Some(profile) => host.clear_browsing_data(profile.clone(), request),
                    None => host.clear_unused_profile(ProfileId::new(owner), request),
                }
                .await;
                if cleared != Ok(true)
                    && let Ok(shown) = cx.update(|window, cx| {
                        window.prompt(
                            gpui::PromptLevel::Critical,
                            &tf("Couldn’t finish resetting “{name}”", &[("name", &name)]),
                            Some(t("Some history or site data may remain. Try again.")),
                            &[t("OK")],
                            cx,
                        )
                    })
                {
                    let _ = shown.await;
                }
            }
        })
        .detach();
    }

    pub(super) fn rename_profile(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.rename_input.read(cx).text().trim().to_owned();
        if name.is_empty() {
            return;
        }
        let Some(edit) = self.rename_sheet.take() else {
            return;
        };
        self.close_sheets(window, cx);
        let state = self.host.store().snapshot();
        let owner = match edit {
            ProfileEdit::Name(profile) => {
                self.host.dispatch(rename_action(profile, name));
                self.profile_name_for = None;
                return;
            }
            _ if !state.settings.spaces_enabled => return,
            ProfileEdit::Move(profile) => {
                self.host
                    .dispatch(Action::MoveSpace(profile, Destination::New(name)));
                return;
            }
            ProfileEdit::LocalName(owner) if available_profile(&state, &owner) => owner,
            ProfileEdit::LocalName(_) => return,
            ProfileEdit::Create => {
                self.host.dispatch(Action::CreateDataProfile(name));
                return;
            }
        };
        let mut names = state.settings.local_profile_names.clone();
        names.insert(owner, name);
        self.host.dispatch(panes::update_settings(
            SettingsPatch::new().set("localProfileNames", names),
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn profile_prompts_translate_the_action_and_preserve_names() {
        crate::i18n::with_locale(crate::i18n::Locale::SimplifiedChinese, || {
            let reset = identity_question("Work {names}", "Studio", false);
            assert_eq!(reset.title, "要重置“Work {names}”吗？");
            assert!(reset.message.contains("清除 Studio"));
            assert_eq!(reset.confirm, "重置个人资料");
            let delete = identity_question("Work", "", true);
            assert_eq!(delete.title, "要删除“Work”吗？");
            assert!(delete.message.contains("永久删除"));
            assert_eq!(delete.confirm, "删除个人资料");
        });
    }
}
