use super::*;

pub fn origin_text(detail: &PluginDetail) -> Option<String> {
    if detail.ignores_user_folder {
        return Some(format!(
            "Official (the folder of the same name in {} is ignored)",
            detail.plugins_folder
        ));
    }
    detail.official.then(|| "Official".to_owned())
}

pub fn status_of(detail: &PluginDetail, describe: bool) -> String {
    let stopped = !detail.loads || (!detail.active && !detail.unsaved);
    if stopped && !detail.problems.is_empty() {
        return detail
            .problems
            .iter()
            .take(2)
            .map(String::as_str)
            .collect::<Vec<_>>()
            .join("; ");
    }
    state_of(detail, describe)
}

pub fn page_status(detail: &PluginDetail) -> String {
    let state = state_of(detail, false);
    if state.is_empty() && detail.enabled && !detail.active && !detail.problems.is_empty() {
        crate::i18n::t("Not running. See Problems below.").to_owned()
    } else {
        state
    }
}

fn state_of(detail: &PluginDetail, describe: bool) -> String {
    if !detail.loads {
        return crate::i18n::t("This plugin can't load").to_owned();
    }
    if detail.unsaved && !detail.active {
        return UNSAVED.to_owned();
    }
    if detail.needs_review {
        return "Its plugin.json changed. Review it to turn it back on.".to_owned();
    }
    let running = if detail.active {
        detail.status.clone()
    } else {
        None
    };
    [describe.then(|| detail.description.clone()), running]
        .into_iter()
        .flatten()
        .filter(|text| !text.is_empty())
        .collect::<Vec<_>>()
        .join(" · ")
}

pub fn plugin_row_line(detail: &PluginDetail) -> String {
    joined(
        [
            origin_text(detail),
            detail.full_control.then(|| FULL_CONTROL_SUMMARY.to_owned()),
            Some(status_of(detail, true)),
        ]
        .into_iter()
        .flatten(),
    )
}

fn lower_first(text: &str) -> String {
    let mut chars = text.chars();
    chars
        .next()
        .map(|first| first.to_lowercase().chain(chars).collect())
        .unwrap_or_default()
}

pub(super) fn plugin_state_line(
    view: &SettingsWindowView,
    name: &str,
    detail: &PluginDetail,
) -> String {
    let ignored = detail.ignores_user_folder.then(|| {
        format!(
            "The folder of the same name in {} is ignored.",
            detail.plugins_folder
        )
    });
    let status = page_status(detail);
    let note = control_note(view, name, detail.official);
    let live = match (status.as_str(), note) {
        ("Running", Some(note)) => Some(format!("Running, {}", lower_first(&note))),
        ("", Some(note)) => Some(note),
        ("", None) => None,
        (_, Some(note)) => Some(format!("{status} · {note}")),
        (_, None) => Some(status),
    };
    joined([live, ignored].into_iter().flatten())
}

pub(super) fn permission_text(p: &crate::look::Palette, text: &str) -> AnyElement {
    let translated = crate::i18n::tr(text).to_owned();
    let body = TextRole::Body.apply(div()).text_color(p.text);
    if let Some((prefix, _)) = translated.split_once(": ") {
        let prefix_len = prefix.len() + 1;
        let highlight = HighlightStyle {
            font_weight: Some(FontWeight::SEMIBOLD),
            ..Default::default()
        };
        body.child(StyledText::new(translated).with_highlights([(0..prefix_len, highlight)]))
            .into_any_element()
    } else {
        body.child(translated).into_any_element()
    }
}

pub(super) fn link_problem_for(status: &ProgramsStatus, programs: &[String]) -> Option<String> {
    match status {
        ProgramsStatus::Failed { reason } => Some(if programs.is_empty() {
            format!("Could not add to PATH: {reason}")
        } else {
            format!("Could not add {} to PATH: {reason}", programs.join(", "))
        }),
        ProgramsStatus::Linked { refused, .. } if !refused.is_empty() => {
            let names = refused
                .iter()
                .map(|(name, _)| name.as_str())
                .collect::<Vec<_>>()
                .join(", ");
            let reasons = refused
                .iter()
                .map(|(_, reason)| reason.as_str())
                .collect::<Vec<_>>()
                .join("; ");
            Some(format!("Could not add {names} to PATH: {reasons}"))
        }
        ProgramsStatus::Linked { .. } | ProgramsStatus::Linking => None,
    }
}

pub(super) fn remove_description(detail: &PluginDetail) -> String {
    if detail.official {
        if detail.programs.is_empty() {
            "Removes the plugin. Saved data is kept.".to_owned()
        } else {
            format!(
                "Removes the plugin and {} from your PATH. Saved data is kept.",
                detail.programs.join(", ")
            )
        }
    } else {
        "Removes the plugin and its permissions. Saved data is kept.".to_owned()
    }
}
