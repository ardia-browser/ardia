use ardia_state::history_index::{
    MAX_EXCLUDED_SITES, MAX_RETENTION_DAYS, MIN_RETENTION_DAYS, normalize_excluded_site,
    valid_retention_days,
};
use ardia_state::settings::SettingsPatch;
use gpui::{AnyElement, Context, SharedString, Styled, Window, div, prelude::*};

use crate::msg::Msg;
use crate::primitives::controls::{ButtonKind, IconButton, PushButton, text_field};
use crate::primitives::icons::{Icon, icon};
use crate::primitives::list::Row;
use crate::primitives::sheets::{Dialog, dialog_actions, dialog_title, sheet_message};
use crate::primitives::tokens::{SheetSize, space, type_size};
use crate::scale::px;
use crate::settings::SettingsWindowView;
use crate::settings::panes::{PopupItem, popup, update_settings};

pub const RETENTION_PRESETS: [u32; 3] = [7, 30, 90];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum HistoryIndexSheet {
    #[default]
    Closed,
    Retention {
        invalid: bool,
    },
    Exclude {
        error: Option<&'static str>,
    },
}

impl HistoryIndexSheet {
    pub const fn is_open(self) -> bool {
        !matches!(self, Self::Closed)
    }
}

pub fn retention_label(days: u32) -> String {
    if days == 1 {
        crate::i18n::t("1 day").to_string()
    } else {
        crate::i18n::tf("{days} days", &[("days", &days.to_string())])
    }
}

pub fn retention_control(view: &SettingsWindowView) -> AnyElement {
    let current = view.state.settings.history_full_text_retention_days;
    let is_custom = !RETENTION_PRESETS.contains(&current);
    let mut items: Vec<PopupItem> = RETENTION_PRESETS
        .iter()
        .map(|&days| PopupItem {
            value: Some(SharedString::from(days.to_string())),
            label: SharedString::from(retention_label(days)),
            checked: current == days,
            verbatim: false,
            msgs: vec![Msg::Command(SharedString::from(format!(
                "settings:historyIndexRetention:{days}"
            )))],
        })
        .collect();
    items.push(PopupItem {
        value: Some(SharedString::new_static("custom")),
        label: SharedString::new_static("Custom…"),
        checked: is_custom,
        verbatim: false,
        msgs: vec![Msg::Command(SharedString::new_static(
            "settings:historyIndexRetentionCustom",
        ))],
    });
    popup(
        view,
        "historyFullTextRetentionDays",
        retention_label(current),
        130.,
        false,
        items,
    )
}

pub fn excluded_sites_control(view: &SettingsWindowView) -> AnyElement {
    PushButton::new("history-index-exclude-add", "Add Site…", &view.look.p)
        .icon(Icon::Plus)
        .on_click(view.emit.click(Msg::Command(SharedString::new_static(
            "settings:historyIndexExcludeSheet",
        ))))
        .into_any_element()
}

pub fn excluded_site_rows(view: &SettingsWindowView) -> Vec<AnyElement> {
    let p = view.look.p;
    let mut sites = view.state.settings.history_full_text_excluded_sites.clone();
    sites.sort();
    sites
        .into_iter()
        .map(|site| {
            let label = site.clone();
            Row::new(
                SharedString::from(format!("history-index-excluded:{site}")),
                &p,
            )
            .icon(icon(Icon::Globe, 14., p.icon))
            .title_element(
                div()
                    .truncate()
                    .text_size(px(type_size::body()))
                    .child(label),
            )
            .child(
                div()
                    .debug_selector({
                        let site = site.clone();
                        move || format!("history-index-exclude-remove:{site}")
                    })
                    .child(
                        IconButton::new(
                            SharedString::from(format!("history-index-exclude-remove:{site}")),
                            Icon::Trash,
                            &p,
                        )
                        .size(ardia_theme::tokens::icon_button::M)
                        .tooltip("Remove", &p)
                        .label(crate::i18n::tf("Remove {site}", &[("site", &site)]))
                        .on_click(view.emit.click(Msg::Command(SharedString::from(format!(
                            "settings:historyIndexExcludeRemove:{site}"
                        ))))),
                    ),
            )
            .into_any_element()
        })
        .collect()
}

pub fn sheet(view: &SettingsWindowView) -> Option<AnyElement> {
    let p = view.look.p;
    match view.history_index {
        HistoryIndexSheet::Closed => None,
        HistoryIndexSheet::Retention { invalid } => Some(
            Dialog::sheet("history-index-retention-sheet", SheetSize::S, &p)
                .on_dismiss(view.emit.dismiss(Msg::Command(SharedString::new_static(
                    "settings:sheetClose",
                ))))
                .child(dialog_title(
                    "Custom Retention",
                    Some(SharedString::new_static(
                        "Keep encrypted page text for how many days?",
                    )),
                    None,
                    &p,
                ))
                .child(
                    div()
                        .mt(px(space::L))
                        .flex()
                        .items_center()
                        .gap(px(space::M))
                        .child(
                            text_field(&view.sheet_amount, &p, invalid)
                                .debug_selector(|| "history-index-retention-days".into())
                                .w(px(space::HUGE * 3.)),
                        )
                        .child(
                            div()
                                .text_size(px(type_size::body()))
                                .text_color(p.text_secondary)
                                .child(crate::i18n::t("days")),
                        ),
                )
                .when(invalid, |this| {
                    this.child(sheet_message(
                        p.destructive,
                        "history-index-retention-invalid",
                        crate::i18n::t("Enter a whole number between 1 and 3650 days."),
                    ))
                })
                .child(dialog_actions(
                    None,
                    None,
                    [
                        PushButton::new("history-index-retention-cancel", "Cancel", &p)
                            .on_click(view.emit.click(Msg::Command(SharedString::new_static(
                                "settings:sheetClose",
                            ))))
                            .into_any_element(),
                        PushButton::new("history-index-retention-save", "Save", &p)
                            .kind(ButtonKind::Primary)
                            .on_click(view.emit.click(Msg::Command(SharedString::new_static(
                                "settings:historyIndexRetentionSave",
                            ))))
                            .into_any_element(),
                    ],
                    &p,
                ))
                .into_any_element(),
        ),
        HistoryIndexSheet::Exclude { error } => Some(
            Dialog::sheet("history-index-exclude-sheet", SheetSize::S, &p)
                .on_dismiss(view.emit.dismiss(Msg::Command(SharedString::new_static(
                    "settings:sheetClose",
                ))))
                .child(dialog_title(
                    "Exclude Site from Indexing",
                    Some(SharedString::new_static(
                        "Existing indexed pages from this site will be removed immediately.",
                    )),
                    None,
                    &p,
                ))
                .child(
                    text_field(&view.site_input, &p, error.is_some())
                        .debug_selector(|| "history-index-exclude-input".into())
                        .mt(px(space::L)),
                )
                .when_some(error, |this, message| {
                    this.child(sheet_message(
                        p.destructive,
                        "history-index-exclude-error",
                        crate::i18n::t(message),
                    ))
                })
                .child(dialog_actions(
                    None,
                    None,
                    [
                        PushButton::new("history-index-exclude-cancel", "Cancel", &p)
                            .on_click(view.emit.click(Msg::Command(SharedString::new_static(
                                "settings:sheetClose",
                            ))))
                            .into_any_element(),
                        PushButton::new("history-index-exclude-confirm", "Exclude", &p)
                            .kind(ButtonKind::Primary)
                            .disabled(view.site_typed.trim().is_empty())
                            .on_click(view.emit.click(Msg::Command(SharedString::new_static(
                                "settings:historyIndexExcludeAdd",
                            ))))
                            .into_any_element(),
                    ],
                    &p,
                ))
                .into_any_element(),
        ),
    }
}

pub fn save_retention(
    view: &mut SettingsWindowView,
    window: &mut Window,
    cx: &mut Context<SettingsWindowView>,
) {
    let typed = view.sheet_amount.read(cx).text().trim().to_owned();
    let parsed = typed
        .parse::<u32>()
        .ok()
        .filter(|&days| valid_retention_days(days));
    match parsed {
        Some(days) => {
            view.host.dispatch(update_settings(
                SettingsPatch::new().set("historyFullTextRetentionDays", days),
            ));
            view.history_index = HistoryIndexSheet::Closed;
            window.focus(&view.focus, cx);
        }
        None => {
            let _ = (MIN_RETENTION_DAYS, MAX_RETENTION_DAYS);
            view.history_index = HistoryIndexSheet::Retention { invalid: true };
        }
    }
    cx.notify();
}

pub fn add_excluded_site(
    view: &mut SettingsWindowView,
    window: &mut Window,
    cx: &mut Context<SettingsWindowView>,
) {
    let Some(site) = normalize_excluded_site(&view.site_typed) else {
        view.history_index = HistoryIndexSheet::Exclude {
            error: Some("Enter a domain, like example.com."),
        };
        cx.notify();
        return;
    };
    let mut sites = view.state.settings.history_full_text_excluded_sites.clone();
    if !sites.contains(&site) {
        if sites.len() >= MAX_EXCLUDED_SITES {
            view.history_index = HistoryIndexSheet::Exclude {
                error: Some("You can exclude up to 500 sites."),
            };
            cx.notify();
            return;
        }
        sites.push(site);
        view.host.dispatch(update_settings(
            SettingsPatch::new().set("historyFullTextExcludedSites", sites),
        ));
    }
    view.history_index = HistoryIndexSheet::Closed;
    window.focus(&view.focus, cx);
    cx.notify();
}

pub fn on_site_input(
    view: &mut SettingsWindowView,
    input: &gpui::Entity<crate::primitives::text_input::TextInput>,
    event: &crate::primitives::text_input::InputEvent,
    window: &mut Window,
    cx: &mut Context<SettingsWindowView>,
) {
    use crate::primitives::text_input::InputEvent;
    match event {
        InputEvent::Submit(_) => {
            if matches!(view.history_index, HistoryIndexSheet::Exclude { .. }) {
                add_excluded_site(view, window, cx);
            } else {
                view.add_kept_site(window, cx);
            }
        }
        InputEvent::Cancel => view.dismiss_top(window, cx),
        InputEvent::Changed { .. } => {
            view.site_typed = input.read(cx).text().to_owned();
            if let crate::settings::SiteSheet::Open(error) = &mut view.site_sheet {
                *error = None;
            }
            if let HistoryIndexSheet::Exclude { error } = &mut view.history_index {
                *error = None;
            }
            cx.notify();
        }
        _ => {}
    }
}

pub fn on_sheet_amount(
    view: &mut SettingsWindowView,
    event: &crate::primitives::text_input::InputEvent,
    window: &mut Window,
    cx: &mut Context<SettingsWindowView>,
) {
    use crate::primitives::text_input::InputEvent;
    match event {
        InputEvent::Submit(_) => {
            if matches!(view.history_index, HistoryIndexSheet::Retention { .. }) {
                save_retention(view, window, cx);
            } else {
                view.save_clean_up(window, cx);
            }
        }
        InputEvent::Cancel => view.dismiss_top(window, cx),
        InputEvent::Changed { .. } => {
            if let Some((_, invalid)) = view.clean_up_sheet.as_mut() {
                *invalid = false;
            }
            if let HistoryIndexSheet::Retention { invalid } = &mut view.history_index {
                *invalid = false;
            }
            cx.notify();
        }
        _ => {}
    }
}

pub fn run_command(
    view: &mut SettingsWindowView,
    id: &str,
    window: &mut Window,
    cx: &mut Context<SettingsWindowView>,
) -> bool {
    if let Some(rest) = id.strip_prefix("settings:historyIndexRetention:") {
        if let Ok(days) = rest.parse::<u32>()
            && valid_retention_days(days)
        {
            view.host.dispatch(update_settings(
                SettingsPatch::new().set("historyFullTextRetentionDays", days),
            ));
        }
        return true;
    }
    if id == "settings:historyIndexRetentionCustom" {
        let current = view.state.settings.history_full_text_retention_days;
        view.history_index = HistoryIndexSheet::Retention { invalid: false };
        view.sheet_amount.update(cx, |input, cx| {
            input.set_label(crate::i18n::t("Keep indexed page text for"));
            input.set_text(current.to_string(), true, cx);
        });
        cx.defer_in(window, |view, window, cx| {
            crate::primitives::text_input::focus_input(&view.sheet_amount, window, cx);
        });
        cx.notify();
        return true;
    }
    if id == "settings:historyIndexRetentionSave" {
        save_retention(view, window, cx);
        return true;
    }
    if id == "settings:historyIndexExcludeSheet" {
        view.history_index = HistoryIndexSheet::Exclude { error: None };
        view.site_typed.clear();
        view.site_input
            .update(cx, |input, cx| input.set_text("", false, cx));
        cx.defer_in(window, |view, window, cx| {
            crate::primitives::text_input::focus_input(&view.site_input, window, cx);
        });
        cx.notify();
        return true;
    }
    if id == "settings:historyIndexExcludeAdd" {
        add_excluded_site(view, window, cx);
        return true;
    }
    if let Some(site) = id.strip_prefix("settings:historyIndexExcludeRemove:") {
        let sites: Vec<String> = view
            .state
            .settings
            .history_full_text_excluded_sites
            .iter()
            .filter(|existing| existing.as_str() != site)
            .cloned()
            .collect();
        if sites.len() != view.state.settings.history_full_text_excluded_sites.len() {
            view.host.dispatch(update_settings(
                SettingsPatch::new().set("historyFullTextExcludedSites", sites),
            ));
        }
        return true;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retention_label_singular_and_plural() {
        assert_eq!(retention_label(1), "1 day");
        assert_eq!(retention_label(7), "7 days");
        assert_eq!(retention_label(30), "30 days");
    }

    #[test]
    fn sheet_open_state_matches_variants() {
        assert!(!HistoryIndexSheet::Closed.is_open());
        assert!(HistoryIndexSheet::Retention { invalid: false }.is_open());
        assert!(HistoryIndexSheet::Exclude { error: None }.is_open());
    }
}
