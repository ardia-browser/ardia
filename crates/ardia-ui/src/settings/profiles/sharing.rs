use super::*;
use crate::i18n::t;
use crate::primitives::{controls::PopUp, pop_up_menu::PopUpChoice};
use crate::settings::panes;

fn menu(
    view: &SettingsWindowView,
    id: &'static str,
    title: &'static str,
    detail: Option<&'static str>,
    label: impl Into<SharedString>,
    build: impl FnOnce() -> Vec<PopUpChoice> + 'static,
) -> AnyElement {
    let p = &view.look.p;
    let trigger = PopUp::raw(SharedString::from(format!("popup:{id}")), label, p).label(title);
    let popup = panes::popup_control(view, id, trigger, 140., false, build);
    let hint = detail.map(|text| t(text).to_owned());
    extra_row(p, id.into(), None, t(title).into(), hint, Some(popup))
}

pub fn space_rows(view: &SettingsWindowView) -> Vec<AnyElement> {
    let Some(id) = selected_profile(view) else {
        return Vec::new();
    };
    let state = view.state.clone();
    let profile = &state.profiles[&id];
    let owner = profile.data_key().to_owned();
    let mode = profile.top_apps_mode();
    let switching = if profile_circles::sharing_profiles(&state, &id).is_empty() {
        "Switching reloads tabs and leaves an empty Space in the old profile."
    } else {
        "Switching reloads tabs using the new profile’s sign-ins."
    };
    let name = profile_circles::local_name(&state, &owner);
    let space = id.clone();
    let profiles = menu(
        view,
        "space-profile",
        "Profile",
        Some(switching),
        name,
        move || {
            let mut items = Vec::new();
            for group in profile_circles::data_groups(&state) {
                let target = profile_circles::Destination::Existing(group.profile_ids[0].clone());
                let action = Action::MoveSpace(space.clone(), target);
                let name = profile_circles::local_name(&state, &group.data_id);
                items.push(PopUpChoice::raw(
                    name,
                    group.data_id == owner,
                    vec![Msg::Store(action)],
                ));
            }
            items.push(PopUpChoice::new(
                "New Profile…",
                false,
                vec![Msg::Command("settings:createIdentityHere".into())],
            ));
            items
        },
    );
    let options = [
        ("none", "None", "Only this Space uses these Top Apps."),
        (
            "profile",
            "Profile",
            "Shares shortcuts with other participating Spaces in this profile.",
        ),
        (
            "all",
            "All",
            "Shares shortcuts across all Spaces that choose All. Sign-ins stay separate.",
        ),
    ];
    let (_, label, detail) = options
        .into_iter()
        .find(|(key, ..)| *key == mode)
        .unwrap_or(options[0]);
    let sharing = menu(
        view,
        "space-sharing",
        "Share Top Apps with",
        Some(detail),
        t(label),
        move || {
            options
                .into_iter()
                .map(|(key, label, _)| {
                    let patch = ardia_state::ProfilePatch::top_apps(key);
                    let action = Action::UpdateProfile {
                        profile: id.clone(),
                        patch,
                    };
                    PopUpChoice::new(label, key == mode, vec![Msg::Store(action)])
                })
                .collect()
        },
    );
    vec![profiles, sharing]
}

pub fn identity_rows(view: &SettingsWindowView) -> Vec<AnyElement> {
    let Some(id) = selected_profile(view) else {
        return Vec::new();
    };
    let state = &view.state;
    let owner = state.profiles[&id].data_key();
    let names = profile_circles::shared_with(state, &id)
        .iter()
        .map(|key| state.profiles[key].name.clone())
        .collect::<Vec<_>>();
    let icon = state.settings.local_profile_icons.get(owner).cloned();
    let owner = owner.to_owned();
    let select = menu(
        view,
        "identity-icon",
        "Profile icon",
        None,
        icon_title(icon.as_deref()),
        move || {
            let symbols = PROFILE_SYMBOLS
                .iter()
                .map(|s| Some(format!("symbol:{}", s.name)));
            std::iter::once(None)
                .chain(symbols)
                .map(|candidate| {
                    let label = icon_title(candidate.as_deref());
                    let checked = candidate == icon;
                    let msg = Msg::SettingsProfileIcon(owner.clone(), candidate);
                    PopUpChoice::raw(label, checked, vec![msg])
                })
                .collect()
        },
    );
    let action = |key: &'static str, title: &'static str, command: &'static str| {
        PushButton::new(key, title, &view.look.p)
            .on_click(view.emit.click(Msg::Command(command.into())))
    };
    let actions = div()
        .flex()
        .items_center()
        .gap(px(space::M))
        .child(action("reset-identity", "Reset…", "settings:resetIdentity"))
        .child(
            action("delete-identity", "Delete…", "settings:deleteIdentity")
                .disabled(!profile_circles::can_delete_profile(state, &id)),
        );
    let p = &view.look.p;
    let spaces = list_of(&names, "and");
    vec![
        select,
        extra_row(
            p,
            "identity-spaces".into(),
            None,
            t("Spaces").into(),
            Some(spaces),
            None,
        ),
        extra_row(
            p,
            "identity-actions".into(),
            None,
            t("Profile data").into(),
            None,
            Some(actions.into_any_element()),
        ),
    ]
}

pub(super) fn identity_pills(
    view: &SettingsWindowView,
    selected: &mut Option<ProfileId>,
) -> Vec<Arc<Profile>> {
    crate::profiles::data_groups(&view.state)
        .into_iter()
        .map(|group| {
            let id = &group.profile_ids[0];
            if selected
                .as_ref()
                .is_some_and(|key| group.profile_ids.contains(key))
            {
                *selected = Some(id.clone());
            }
            let mut pill = view.state.profiles[id].as_ref().clone();
            pill.name = profile_circles::local_name(&view.state, &group.data_id);
            pill.icon = view
                .state
                .settings
                .local_profile_icons
                .get(&group.data_id)
                .cloned();
            pill.switcher_dot = false;
            Arc::new(pill)
        })
        .collect()
}

pub fn description(view: &SettingsWindowView, id: &str) -> Option<String> {
    let state = &view.state;
    let profile = selected_profile(view)?;
    let sharing = profile_circles::shared_with(state, &profile).len() > 1;
    let spaces = state.settings.spaces_enabled;
    let only = state.profile_order.len() <= 1;
    let text = match id {
        "profiles.icon" => {
            return state.profiles[&profile]
                .icon
                .as_deref()
                .map(|icon| icon_title(Some(icon)));
        }
        "profiles.syncThisProfile" if sharing => {
            "Its tabs sync here; the data it shares syncs with the profile that owns it."
        }
        "profiles.clearBrowsingData" if sharing && !spaces => {
            "History, cookies, site data and cached files, for every profile that shares them."
        }
        "profiles.clearBrowsingData" => {
            "History, cookies, site data and cached files for this profile."
        }
        "profiles.deleteProfile" if spaces && only => "You can't delete your only Space.",
        "profiles.deleteProfile"
            if spaces && profile_circles::owns_shared_data(state, &profile) =>
        {
            "Other Spaces depend on this Space for their browsing data. Remove them first."
        }
        "profiles.deleteProfile" if spaces && sharing => {
            "Removes this Space and its tabs. Your profile stays."
        }
        "profiles.deleteProfile" if spaces => {
            "This is the last Space in this profile. To remove both, go to Profiles."
        }
        "profiles.deleteProfile" if only => "You can't delete your only profile.",
        "profiles.deleteProfile" if sharing => "Removes its tabs. The data it shares stays.",
        "profiles.deleteProfile" => "Removes its tabs, history, bookmarks and site data.",
        "profiles.shareTopApps" if profile_circles::data_sharing_profile_ids(state).is_empty() => {
            "For profiles that share data with another. None do yet."
        }
        "profiles.shareTopApps" => {
            "For profiles that share data: the same Top Apps, one live page each."
        }
        _ => return None,
    };
    Some(text.to_owned())
}
