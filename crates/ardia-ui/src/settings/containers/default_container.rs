use gpui::AnyElement;

use crate::msg::Msg;
use crate::settings::SettingsWindowView;
use crate::settings::panes::{default_profile, raw_choice_popup, selected_profile};
use crate::settings::rows::Row;
use ardia_state::Action;

pub(in crate::settings) fn picker(view: &SettingsWindowView, row: &'static Row) -> AnyElement {
    let profile = selected_profile(view).unwrap_or_else(|| default_profile(view));
    let found = view.state.profile(profile.as_str());
    let current = found
        .and_then(|p| p.default_container())
        .map(|c| c.id.to_string())
        .unwrap_or_default();
    let options = std::iter::once((String::new(), crate::i18n::t("None").to_owned()))
        .chain(
            found
                .into_iter()
                .flat_map(|p| &p.containers)
                .map(|c| (c.id.to_string(), c.name.clone())),
        )
        .collect();
    let off = !crate::popovers::tab_menu_extras::TAB_CONTAINERS;
    raw_choice_popup(view, row, &current, options, 160., off, |value| {
        vec![Msg::Store(Action::SetDefaultContainer {
            profile: profile.clone(),
            container: Some(value)
                .filter(|v| !v.is_empty())
                .map(ardia_state::ContainerId::new),
        })]
    })
}
