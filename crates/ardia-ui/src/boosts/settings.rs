use std::collections::BTreeMap;

use ardia_state::boosts::{Boost, BoostPatch, EVERY_SITE};
use ardia_state::{Action, ProfileId, WindowId};
use gpui::{
    AnyElement, Context, ElementId, InteractiveElement, IntoElement, ParentElement, SharedString,
    Styled, Window, div,
};

use crate::boosts::describe::change_summary;
use crate::host::{Confirmation, SETTINGS_WINDOW_ID};
use crate::msg::Msg;
use crate::primitives::controls::{IconButton, Toggle};
use crate::primitives::icons::{Icon, icon};
use crate::primitives::list::Row;
use crate::scale::px;
use crate::settings::SettingsWindowView;
use crate::settings::panes::selected_profile;

pub const PREFIX: &str = "settings:boost:";
pub const IMPORT: &str = "settings:boost:import";
pub const NEW: &str = "settings:boost:new";
pub const EMPTY_TITLE: &str = "No Boosts yet";
pub const EMPTY_TEXT: &str = "Open Site Controls on any page and choose New Boost.";

fn msg(rest: impl AsRef<str>) -> Msg {
    Msg::Command(SharedString::from(format!("{PREFIX}{}", rest.as_ref())))
}

pub fn by_site(boosts: &[Boost]) -> Vec<(String, Vec<&Boost>)> {
    let mut sites: BTreeMap<&str, Vec<&Boost>> = BTreeMap::new();
    for boost in boosts {
        sites.entry(boost.domain.as_str()).or_default().push(boost);
    }
    let mut sites: Vec<(String, Vec<&Boost>)> = sites
        .into_iter()
        .map(|(domain, mut list)| {
            list.sort_by_key(|boost| boost.name.to_lowercase());
            (domain.to_owned(), list)
        })
        .collect();
    sites.sort_by(|(a, _), (b, _)| match (a == EVERY_SITE, b == EVERY_SITE) {
        (true, false) => std::cmp::Ordering::Less,
        (false, true) => std::cmp::Ordering::Greater,
        _ => a.cmp(b),
    });
    sites
}

fn icon_button(
    view: &SettingsWindowView,
    id: String,
    glyph: Icon,
    tooltip: &'static str,
    on: Msg,
) -> AnyElement {
    let p = view.look.p;
    let selector = id.clone();
    div()
        .debug_selector(move || selector)
        .child(
            IconButton::new(ElementId::Name(id.into()), glyph, &p)
                .square(22., 5.)
                .glyph(12.)
                .tooltip(tooltip, &p)
                .on_click(view.emit.click(on)),
        )
        .into_any_element()
}

fn boost_row(view: &SettingsWindowView, boost: &Boost) -> AnyElement {
    let p = view.look.p;
    let id = boost.id.clone();
    let emit = view.emit.clone();
    let open = msg(format!("edit:{id}"));
    let toggle_id = id.clone();
    let toggle_emit = view.emit.clone();
    let selector = format!("boost-row:{id}");
    div()
        .debug_selector(move || selector)
        .child(
            Row::new(ElementId::Name(format!("boost:{id}").into()), &p)
                .native(true)
                .title(boost.name.clone())
                .description(change_summary(boost))
                .on_click(move |_, window, cx| emit.send(open.clone(), window, cx))
                .child(icon_button(
                    view,
                    format!("boost-duplicate:{id}"),
                    Icon::PlusSquareOnSquare,
                    "Duplicate",
                    msg(format!("duplicate:{id}")),
                ))
                .child(icon_button(
                    view,
                    format!("boost-delete:{id}"),
                    Icon::Trash,
                    "Delete…",
                    msg(format!("delete:{id}")),
                ))
                .child(
                    Toggle::new(
                        ElementId::Name(format!("boost-toggle:{id}").into()),
                        boost.enabled,
                        &p,
                    )
                    .label(format!("{} enabled", boost.name))
                    .native(true)
                    .on_toggle(move |on, window, cx| {
                        toggle_emit.send(msg(format!("toggle:{on}:{toggle_id}")), window, cx)
                    }),
                ),
        )
        .into_any_element()
}

fn site_header(view: &SettingsWindowView, domain: &str) -> AnyElement {
    let p = view.look.p;
    let title = if domain == EVERY_SITE {
        "Every site"
    } else {
        domain
    };
    Row::new(ElementId::Name(format!("boost-site:{domain}").into()), &p)
        .native(true)
        .icon(
            div()
                .flex_none()
                .size(px(20.))
                .flex()
                .items_center()
                .justify_center()
                .child(icon(Icon::Globe, 13., p.icon)),
        )
        .title(title.to_owned())
        .into_any_element()
}

pub fn rows(view: &SettingsWindowView) -> Vec<AnyElement> {
    let p = view.look.p;
    let Some(profile) = selected_profile(view) else {
        return Vec::new();
    };
    let boosts = view.state.boosts_of(&profile);
    if boosts.is_empty() {
        return vec![
            Row::new("boost-empty", &p)
                .native(true)
                .title(EMPTY_TITLE)
                .description(EMPTY_TEXT)
                .into_any_element(),
        ];
    }
    by_site(boosts)
        .into_iter()
        .flat_map(|(domain, list)| {
            std::iter::once(site_header(view, &domain))
                .chain(list.into_iter().map(|boost| boost_row(view, boost)))
                .collect::<Vec<_>>()
        })
        .collect()
}

fn replace_enabled(view: &SettingsWindowView, profile: &ProfileId, id: &str, on: bool) {
    view.host.dispatch(Action::UpdateBoost {
        profile: profile.clone(),
        id: id.to_owned(),
        patch: Box::new(BoostPatch::enabled(on)),
    });
}

fn duplicate(view: &SettingsWindowView, profile: &ProfileId, id: &str) {
    if let Some(boost) = view
        .state
        .boosts_of(profile)
        .iter()
        .find(|boost| boost.id == id)
    {
        view.host.dispatch(Action::AddBoost {
            profile: profile.clone(),
            boost: Box::new(boost.duplicate(0.0)),
        });
    }
}

fn delete_after_asking(
    view: &SettingsWindowView,
    profile: ProfileId,
    id: String,
    cx: &mut Context<SettingsWindowView>,
) {
    let Some(boost) = view
        .state
        .boosts_of(&profile)
        .iter()
        .find(|boost| boost.id == id)
    else {
        return;
    };
    let answer = view.host.confirm_in_window(
        WindowId::new(SETTINGS_WINDOW_ID),
        Confirmation {
            title: format!("Delete “{}”?", boost.name),
            message: "Deleting a Boost can't be undone.".to_owned(),
            confirm: "Delete".to_owned(),
            destructive: true,
        },
    );
    let host = view.host.clone();
    cx.spawn(async move |_, _| {
        if answer.await.unwrap_or(false) {
            host.dispatch(Action::DeleteBoost { profile, id });
        }
    })
    .detach();
}

pub fn run(
    view: &mut SettingsWindowView,
    command: &str,
    window: &mut Window,
    cx: &mut Context<SettingsWindowView>,
) {
    let Some(profile) = selected_profile(view) else {
        return;
    };
    let rest = command.strip_prefix(PREFIX).unwrap_or(command);
    match rest.split_once(':') {
        None if rest == "import" => view
            .boosts
            .update(cx, |layer, cx| layer.import(profile, None, window, cx)),
        None if rest == "new" => view
            .boosts
            .update(cx, |layer, cx| layer.create(profile, window, cx)),
        Some(("edit", id)) => {
            let id = id.to_owned();
            view.boosts
                .update(cx, |layer, cx| layer.edit(profile, id, window, cx))
        }
        Some(("toggle", rest)) => {
            if let Some((on, id)) = rest.split_once(':') {
                replace_enabled(view, &profile, id, on == "true");
            }
        }
        Some(("duplicate", id)) => duplicate(view, &profile, id),
        Some(("delete", id)) => delete_after_asking(view, profile, id.to_owned(), cx),
        _ => {}
    }
}
