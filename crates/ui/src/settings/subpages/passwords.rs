use super::{Sheet, call, value};
use crate::primitives::row_keys::row_keys;
use crate::settings::data::{SavedPassword, SettingsCall, SettingsQuery};
use crate::settings::{SettingsWindowView, data};
use gpui::Context;
use serde_json::Value;
use state::ProfileId;

pub(super) fn unlocked(view: &SettingsWindowView, profile: &ProfileId) -> bool {
    value(view, SettingsQuery::PasswordsUnlocked(profile.clone()))
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
}

pub(crate) struct PasswordRow {
    pub(super) key: String,
    pub(super) saved: SavedPassword,
    site_lower: String,
    username_lower: String,
}

impl PasswordRow {
    pub(crate) fn list(saved: Vec<SavedPassword>) -> Vec<Self> {
        let names: Vec<String> = saved.iter().map(password_name).collect();
        let keys = row_keys(&names);
        saved
            .into_iter()
            .zip(keys)
            .map(|(saved, key)| PasswordRow::new(saved, key))
            .collect()
    }

    fn new(saved: SavedPassword, key: String) -> Self {
        PasswordRow {
            key,
            site_lower: format!("{}\n{}", saved.origin, data::host_label(&saved.origin))
                .to_lowercase(),
            username_lower: saved.username.to_lowercase(),
            saved,
        }
    }

    pub(crate) fn matches(&self, wanted: &str) -> bool {
        wanted.is_empty()
            || self.site_lower.contains(wanted)
            || self.username_lower.contains(wanted)
    }
}

pub(super) fn password_name(saved: &SavedPassword) -> String {
    format!("{}\n{}", saved.origin, saved.username)
}

pub(super) fn password_named(
    view: &SettingsWindowView,
    profile: &ProfileId,
    name: &str,
) -> Option<SavedPassword> {
    passwords_list(view, profile)
        .into_iter()
        .find(|saved| password_name(saved) == name)
}

fn passwords_list(view: &SettingsWindowView, profile: &ProfileId) -> Vec<SavedPassword> {
    value(view, SettingsQuery::Passwords(profile.clone()))
        .map(|v| data::passwords_of(&v))
        .unwrap_or_default()
}

pub(super) fn reveal_password(view: &mut SettingsWindowView, cx: &mut Context<SettingsWindowView>) {
    let Some(Sheet::Password { profile, saved, .. }) = view.sub.sheet.clone() else {
        return;
    };
    let asked_for = profile.clone();
    view.sub.reveal_ticket += 1;
    let ticket = view.sub.reveal_ticket;
    call(
        view,
        SettingsCall::RevealPassword {
            profile,
            origin: saved.origin.clone(),
            username: saved.username.clone(),
        },
        cx,
        move |view, result, _| {
            if view.sub.reveal_ticket != ticket || !unlocked(view, &asked_for) {
                return;
            }
            let secret = result
                .ok()
                .and_then(|v| v.get("password").and_then(Value::as_str).map(str::to_owned));
            if let Some(Sheet::Password {
                profile: open_for,
                saved: open,
                revealed,
                ..
            }) = view.sub.sheet.as_mut()
                && *open_for == asked_for
                && *open == saved
            {
                *revealed = secret;
            }
        },
    );
}
