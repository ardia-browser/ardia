use crate::msg::Msg;
use crate::primitives::controls::Checkbox;
use crate::scale::px;
use crate::settings::{SettingsWindowView, panes};
use ardia_state::{Action, ProfilePatch};
use gpui::{AnyElement, IntoElement, ParentElement, SharedString, Styled, div, prelude::*};

pub const SUGGEST: crate::settings::rows::Options = &[
    ("searchSuggestions", "Searches"),
    ("commandBarHistory", "Pages from history"),
    ("suggestOpenTabs", "Suggest open tabs"),
];

pub(crate) fn checklist(
    view: &SettingsWindowView,
    items: Vec<(&'static str, SharedString, bool, Msg)>,
    as_control: bool,
) -> (Option<AnyElement>, Option<AnyElement>) {
    let p = view.look.p;
    let control = div()
        .when(!as_control, |this| this.mt(px(8.)))
        .flex()
        .flex_col()
        .gap(px(6.))
        .children(items.into_iter().map(|(key, label, on, msg)| {
            let emit = view.emit.clone();
            div()
                .debug_selector(move || format!("check:{key}"))
                .line_height(px(crate::primitives::tokens::line_height::body()))
                .child(
                    Checkbox::new(SharedString::from(format!("check:{key}")), on, label, &p)
                        .on_toggle(move |_, window, cx| emit.send(msg.clone(), window, cx)),
                )
        }))
        .into_any_element();
    let mut control = Some(control);
    (
        as_control.then(|| control.take()).flatten(),
        (!as_control).then(|| control.take()).flatten(),
    )
}

pub(crate) fn checklist_item(view: &SettingsWindowView, key: &'static str) -> (bool, Msg) {
    if key != "suggestOpenTabs" {
        let on = panes::bool_value(&view.state.settings, key);
        return (on, panes::set(key, !on));
    }
    let profile = panes::selected_profile(view).unwrap_or_else(|| panes::default_profile(view));
    let on = view
        .state
        .profiles
        .get(&profile)
        .is_none_or(|profile| profile.suggests_open_tabs());
    (
        on,
        Msg::Store(Action::UpdateProfile {
            profile,
            patch: ProfilePatch {
                suggest_open_tabs: Some(!on),
                ..ProfilePatch::default()
            },
        }),
    )
}
