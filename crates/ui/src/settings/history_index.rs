use gpui::{AnyElement, Context, Entity, SharedString, Subscription, Window, div, prelude::*};
use state::history_index::{
    IndexRule, IndexStats, IndexStatus, KEEP_FOREVER, MAX_RETENTION_DAYS, RuleKind,
    normalize_rules, valid_retention_days,
};
use state::settings::SettingsPatch;

use crate::host::IndexReply;
use crate::i18n::{t, tf};
use crate::msg::Msg;
use crate::pages::history::ClearRange;
use crate::popovers::downloads::human_bytes;
use crate::primitives::controls::{IconButton, PushButton, text_field};
use crate::primitives::icons::{Icon, icon};
use crate::primitives::list::group;
use crate::primitives::text_input::{InputEvent, TextInput, text_field_style};
use crate::primitives::tokens::{space, type_size};
use crate::scale::px;
use crate::settings::SettingsWindowView;
use crate::settings::data::grouped_thousands;
use crate::settings::panes::{PopupItem, popup, update_settings};
use crate::settings::subpages::{COMMAND, Detail, TitleLine, header, row};

pub const OPEN: &str = "settings:sub:open:historyIndex";
const PRESETS: [u32; 5] = [7, 30, 90, 365, KEEP_FOREVER];
const DAYS_WIDTH: f32 = 72.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum List {
    #[default]
    Block,
    Allow,
}

impl List {
    const fn setting(self) -> &'static str {
        match self {
            Self::Block => "historyFullTextBlockRules",
            Self::Allow => "historyFullTextAllowRules",
        }
    }

    const fn key(self) -> &'static str {
        match self {
            Self::Block => "block",
            Self::Allow => "allow",
        }
    }

    fn rules(self, view: &SettingsWindowView) -> &[String] {
        match self {
            Self::Block => &view.state.settings.history_full_text_block_rules,
            Self::Allow => &view.state.settings.history_full_text_allow_rules,
        }
    }
}

#[derive(Clone, Copy)]
struct Undeleted {
    since_ms: Option<i64>,
}

#[derive(Default)]
pub(crate) struct HistoryIndexPage {
    rule: Option<Entity<TextInput>>,
    typed: String,
    kind: RuleKind,
    list: List,
    error: Option<String>,
    days: Option<Entity<TextInput>>,
    choosing_days: bool,
    bad_days: bool,
    stats: Option<Result<IndexStats, IndexStatus>>,
    deleting: bool,
    undeleted: Option<Undeleted>,
    _watch: Vec<Subscription>,
}

impl HistoryIndexPage {
    pub(crate) fn inputs(&self) -> impl Iterator<Item = &Entity<TextInput>> {
        self.rule.iter().chain(&self.days)
    }
}

#[cfg(test)]
impl HistoryIndexPage {
    pub(crate) fn problem(&self) -> Option<&str> {
        self.error.as_deref()
    }

    #[cfg(test)]
    pub(crate) fn stored_pages(&self) -> Option<u64> {
        self.stats.and_then(Result::ok).map(|stats| stats.pages)
    }
}

fn action(text: impl std::fmt::Display) -> Msg {
    Msg::Command(format!("{COMMAND}historyIndex:{text}").into())
}

pub(crate) fn prepare(
    view: &mut SettingsWindowView,
    window: &mut Window,
    cx: &mut Context<SettingsWindowView>,
) {
    let style = text_field_style(&view.look);
    let rule = cx.new(|cx| TextInput::exact("example.com", cx).tab_to_next());
    let days = cx.new(|cx| TextInput::exact("45", cx));
    for input in [&rule, &days] {
        input.update(cx, |input, cx| input.set_style(style, cx));
    }
    rule.update(cx, |input, _| {
        input.set_label(t("Site, pattern or regular expression"))
    });
    days.update(cx, |input, _| input.set_label(t("Days to keep page text")));
    let watch = vec![
        cx.subscribe_in(&rule, window, |view, input, event: &InputEvent, _, cx| {
            match event {
                InputEvent::Submit(_) => add_rule(view, cx),
                InputEvent::Changed { .. } => {
                    view.sub.history_index.typed = input.read(cx).text().to_owned();
                    view.sub.history_index.error = None;
                }
                _ => return,
            }
            cx.notify();
        }),
        cx.subscribe_in(&days, window, |view, _, event: &InputEvent, _, cx| {
            match event {
                InputEvent::Submit(_) => save_days(view, cx),
                InputEvent::Changed { .. } => view.sub.history_index.bad_days = false,
                _ => return,
            }
            cx.notify();
        }),
    ];
    view.sub.history_index = HistoryIndexPage {
        rule: Some(rule),
        days: Some(days),
        _watch: watch,
        ..HistoryIndexPage::default()
    };
    refresh(view, cx);
}

pub(crate) fn follow_changes(view: &SettingsWindowView, cx: &mut Context<SettingsWindowView>) {
    if view.sub.detail == Some(Detail::HistoryIndex) {
        refresh(view, cx);
    }
}

fn refresh(view: &SettingsWindowView, cx: &mut Context<SettingsWindowView>) {
    show_stats(view.host.page_text_stats(), cx);
}

fn show_stats(reply: IndexReply<IndexStats>, cx: &mut Context<SettingsWindowView>) {
    cx.spawn(async move |this, cx| {
        let stats = reply.await.unwrap_or(Err(IndexStatus::Unavailable));
        let _ = this.update(cx, |view, cx| {
            view.sub.history_index.stats = Some(stats);
            view.sub.history_index.deleting = false;
            cx.notify();
        });
    })
    .detach();
}

fn set_rules(
    view: &SettingsWindowView,
    list: List,
    rules: Vec<String>,
    cx: &mut Context<SettingsWindowView>,
) {
    view.host.dispatch(update_settings(
        SettingsPatch::new().set(list.setting(), rules),
    ));
    refresh(view, cx);
}

fn add_rule(view: &mut SettingsWindowView, cx: &mut Context<SettingsWindowView>) {
    let (list, kind) = (view.sub.history_index.list, view.sub.history_index.kind);
    let added = IndexRule::new(kind, &view.sub.history_index.typed).and_then(|rule| {
        let mut rules = list.rules(view).to_vec();
        rules.push(rule.to_setting());
        normalize_rules(&rules)
    });
    match added {
        Err(problem) => view.sub.history_index.error = Some(problem.reason),
        Ok(rules) => {
            set_rules(view, list, rules, cx);
            view.sub.history_index.typed.clear();
            view.sub.history_index.error = None;
            if let Some(input) = view.sub.history_index.rule.clone() {
                input.update(cx, |input, cx| input.set_text("", false, cx));
            }
        }
    }
}

fn keep_for(view: &mut SettingsWindowView, days: u32, cx: &mut Context<SettingsWindowView>) {
    view.sub.history_index.choosing_days = false;
    view.host.dispatch(update_settings(
        SettingsPatch::new().set("historyFullTextRetentionDays", days),
    ));
    refresh(view, cx);
}

fn save_days(view: &mut SettingsWindowView, cx: &mut Context<SettingsWindowView>) {
    let typed = view.sub.history_index.days.as_ref().map(|input| {
        let text = input.read(cx).text().trim().to_owned();
        text.parse().ok().filter(|days| valid_retention_days(*days))
    });
    match typed.flatten() {
        Some(days) => keep_for(view, days, cx),
        None => view.sub.history_index.bad_days = true,
    }
}

fn delete(
    view: &mut SettingsWindowView,
    range: ClearRange,
    window: &mut Window,
    cx: &mut Context<SettingsWindowView>,
) {
    let question = crate::host::Confirmation {
        title: t("Delete page text?").to_owned(),
        message: if range == ClearRange::All {
            t("All stored page text is deleted from this device. Your history stays.").to_owned()
        } else {
            t("Page text from this time is deleted from this device. Your history stays.")
                .to_owned()
        },
        confirm: t("Delete").to_owned(),
        destructive: true,
    };
    let answer = view.host.confirm_attached(window, cx, question);
    cx.spawn(async move |this, cx| {
        if answer.await.unwrap_or(false) {
            let since_ms = range.span_ms().map(|span| state::store::now_ms() - span);
            let _ = this.update(cx, |view, cx| delete_now(view, since_ms, cx));
        }
    })
    .detach();
}

fn delete_now(
    view: &mut SettingsWindowView,
    since_ms: Option<i64>,
    cx: &mut Context<SettingsWindowView>,
) {
    let reply = view.host.delete_page_text(since_ms);
    view.sub.history_index.deleting = true;
    view.sub.history_index.undeleted = None;
    cx.notify();
    cx.spawn(async move |this, cx| {
        let deleted = reply.await.is_ok_and(|result| result.is_ok());
        let _ = this.update(cx, |view, cx| {
            if !deleted {
                view.sub.history_index.undeleted = Some(Undeleted { since_ms });
            }
            refresh(view, cx);
        });
    })
    .detach();
}

pub(crate) fn run(
    view: &mut SettingsWindowView,
    command: &str,
    window: &mut Window,
    cx: &mut Context<SettingsWindowView>,
) {
    let (name, value) = command.split_once(':').unwrap_or((command, ""));
    match name {
        "add" => add_rule(view, cx),
        "list" => {
            view.sub.history_index.list = if value == "allow" {
                List::Allow
            } else {
                List::Block
            };
        }
        "kind" => {
            view.sub.history_index.kind = if value == "regex" {
                RuleKind::Regex
            } else {
                RuleKind::Glob
            };
            view.sub.history_index.error = None;
        }
        "remove" => {
            let (list, rule) = match value.split_once(':') {
                Some(("allow", rule)) => (List::Allow, rule),
                Some((_, rule)) => (List::Block, rule),
                None => return,
            };
            let mut rules = list.rules(view).to_vec();
            rules.retain(|kept| kept != rule);
            set_rules(view, list, rules, cx);
        }
        "keep" => match value.parse() {
            Ok(days) => keep_for(view, days, cx),
            Err(_) => {
                view.sub.history_index.choosing_days = true;
                if let Some(input) = view.sub.history_index.days.clone() {
                    cx.defer_in(window, move |_, window, cx| {
                        crate::primitives::text_input::focus_input(&input, window, cx);
                    });
                }
            }
        },
        "saveDays" => save_days(view, cx),
        "delete" => {
            if let Some(range) = ClearRange::ALL
                .into_iter()
                .find(|range| range.key() == value)
            {
                delete(view, range, window, cx);
            }
        }
        "retry" => match view.sub.history_index.undeleted {
            Some(Undeleted { since_ms }) => delete_now(view, since_ms, cx),
            None => {
                view.sub.history_index.stats = None;
                show_stats(view.host.retry_page_text(), cx);
            }
        },
        _ => return,
    }
    cx.notify();
}

pub fn keep_label(days: u32) -> String {
    match days {
        KEEP_FOREVER => t("Forever").to_owned(),
        1 => t("1 day").to_owned(),
        365 => t("1 year").to_owned(),
        days => tf("{days} days", &[("days", &days.to_string())]),
    }
}

fn status_text(page: &HistoryIndexPage) -> (String, String) {
    match page.stats {
        _ if page.deleting => (t("Deleting…").to_owned(), String::new()),
        _ if page.undeleted.is_some() => (
            t("Page text couldn’t be deleted").to_owned(),
            t("It’s still stored on this device.").to_owned(),
        ),
        None => (t("Checking…").to_owned(), String::new()),
        Some(Ok(IndexStats { pages: 1, bytes })) => (
            t("1 page").to_owned(),
            tf(
                "{size} on this device",
                &[("size", &human_bytes(bytes as f64))],
            ),
        ),
        Some(Ok(IndexStats { pages, bytes })) => (
            tf("{count} pages", &[("count", &grouped_thousands(pages))]),
            tf(
                "{size} on this device",
                &[("size", &human_bytes(bytes as f64))],
            ),
        ),
        Some(Err(IndexStatus::KeyUnavailable)) => (
            t("Page text is locked").to_owned(),
            t("Ardia couldn’t read its key. Unlock this device’s keychain, then try again.")
                .to_owned(),
        ),
        Some(Err(_)) => (
            t("Page text isn’t available right now").to_owned(),
            t("Ardia tries again when you open a page.").to_owned(),
        ),
    }
}

fn choice(label: String, checked: bool, msg: Msg) -> PopupItem {
    PopupItem {
        value: None,
        label: label.into(),
        checked,
        verbatim: false,
        msgs: vec![msg],
    }
}

fn stored_rows(view: &SettingsWindowView) -> Vec<AnyElement> {
    let p = view.look.p;
    let page = &view.sub.history_index;
    let (title, detail) = status_text(page);
    let ready = matches!(page.stats, Some(Ok(_)));
    let has_pages = matches!(page.stats, Some(Ok(stats)) if stats.pages > 0);
    let control = if page.undeleted.is_none() && (ready || page.stats.is_none()) {
        popup(
            view,
            ("historyIndexDelete", "Delete page text"),
            "Delete…",
            0.,
            !has_pages || page.deleting,
            ClearRange::ALL
                .into_iter()
                .map(|range| {
                    let msg = action(format_args!("delete:{}", range.key()));
                    choice(t(range.title()).to_owned(), false, msg)
                })
                .collect(),
        )
    } else {
        div()
            .debug_selector(|| "history-index-retry".into())
            .child(
                PushButton::new("history-index-retry", "Try Again", &p)
                    .on_click(view.emit.click(action("retry"))),
            )
            .into_any_element()
    };
    let days = view.state.settings.history_full_text_retention_days;
    let mut choices: Vec<PopupItem> = PRESETS
        .into_iter()
        .map(|preset| {
            let msg = action(format_args!("keep:{preset}"));
            choice(keep_label(preset), preset == days, msg)
        })
        .collect();
    let custom = !PRESETS.contains(&days);
    choices.push(choice(
        t("Custom…").to_owned(),
        custom,
        action("keep:custom"),
    ));
    let mut rows = vec![
        row("history-index-stored", &p)
            .title_line(title)
            .when(!detail.is_empty(), |row| row.description(detail))
            .child(control)
            .into_any_element(),
        row("history-index-keep", &p)
            .title("Keep page text for")
            .description("Older pages are deleted automatically.")
            .child(popup(
                view,
                ("historyIndexKeep", "Keep page text for"),
                keep_label(days),
                0.,
                false,
                choices,
            ))
            .into_any_element(),
    ];
    if page.choosing_days {
        rows.push(
            row("history-index-days", &p)
                .title("Days to keep page text")
                .when(page.bad_days, |row| {
                    row.description(tf(
                        "Enter a whole number from 1 to {most}.",
                        &[("most", &MAX_RETENTION_DAYS.to_string())],
                    ))
                })
                .child(
                    text_field(page.days.as_ref(), &p, page.bad_days)
                        .debug_selector(|| "history-index-days-field".into())
                        .w(px(DAYS_WIDTH)),
                )
                .child(
                    PushButton::new("history-index-days-save", "Save", &p)
                        .on_click(view.emit.click(action("saveDays"))),
                )
                .into_any_element(),
        );
    }
    rows
}

fn rule_row(view: &SettingsWindowView, list: List, raw: &str) -> AnyElement {
    let p = view.look.p;
    let rule = IndexRule::parse(raw).ok();
    let kind = rule.as_ref().map(IndexRule::kind).unwrap_or_default();
    let shown = rule.as_ref().map_or(raw, IndexRule::pattern).to_owned();
    let detail = match (list, kind) {
        (List::Block, RuleKind::Glob) => "Blocked",
        (List::Block, RuleKind::Regex) => "Blocked · Regular expression",
        (List::Allow, RuleKind::Glob) => "Allowed",
        (List::Allow, RuleKind::Regex) => "Allowed · Regular expression",
    };
    let key = format!("{}:{raw}", list.key());
    row(format!("history-index-rule:{key}"), &p)
        .icon(icon(
            match list {
                List::Block => Icon::XMark,
                List::Allow => Icon::Check,
            },
            14.,
            p.icon,
        ))
        .title_line(shown.clone())
        .description(t(detail))
        .child(
            IconButton::new(
                SharedString::from(format!("history-index-remove:{key}")),
                Icon::Trash,
                &p,
            )
            .size(theme::tokens::icon_button::M)
            .tooltip("Remove", &p)
            .label(tf("Remove {rule}", &[("rule", &shown)]))
            .on_click(view.emit.click(action(format_args!("remove:{key}")))),
        )
        .into_any_element()
}

fn add_row(view: &SettingsWindowView) -> AnyElement {
    let p = view.look.p;
    let page = &view.sub.history_index;
    let list = |list: List, label: &'static str| {
        let msg = action(format_args!("list:{}", list.key()));
        choice(t(label).to_owned(), page.list == list, msg)
    };
    let kind = |kind: RuleKind, label: &'static str, key: &str| {
        let msg = action(format_args!("kind:{key}"));
        choice(t(label).to_owned(), page.kind == kind, msg)
    };
    row("history-index-add", &p)
        .title_element(
            text_field(page.rule.as_ref(), &p, page.error.is_some())
                .debug_selector(|| "history-index-rule-field".into()),
        )
        .child(popup(
            view,
            ("historyIndexList", "Block or allow"),
            match page.list {
                List::Block => "Block",
                List::Allow => "Allow",
            },
            0.,
            false,
            vec![list(List::Block, "Block"), list(List::Allow, "Allow")],
        ))
        .child(popup(
            view,
            ("historyIndexKind", "Kind of rule"),
            match page.kind {
                RuleKind::Glob => "Pattern",
                RuleKind::Regex => "Regular expression",
            },
            0.,
            false,
            vec![
                kind(RuleKind::Glob, "Pattern", "glob"),
                kind(RuleKind::Regex, "Regular expression", "regex"),
            ],
        ))
        .child(
            div()
                .debug_selector(|| "history-index-add-rule".into())
                .child(
                    PushButton::new("history-index-add-rule", "Add", &p)
                        .disabled(page.typed.trim().is_empty())
                        .on_click(view.emit.click(action("add"))),
                ),
        )
        .into_any_element()
}

pub(crate) fn page(view: &SettingsWindowView) -> AnyElement {
    let p = view.look.p;
    let mut rules: Vec<AnyElement> = [List::Block, List::Allow]
        .into_iter()
        .flat_map(|list| list.rules(view).iter().map(move |rule| (list, rule)))
        .map(|(list, rule)| rule_row(view, list, rule))
        .collect();
    rules.push(add_row(view));
    let allows = !List::Allow.rules(view).is_empty();
    let (note, color) = match &view.sub.history_index.error {
        Some(problem) => (problem.clone(), p.destructive),
        None => (
            t("Use example.com for a whole site, or x.com/*/status/* for part of one.").to_owned(),
            p.text_tertiary,
        ),
    };
    div()
        .child(header(
            &p,
            "Stored on this device",
            Some(SharedString::new_static(t(
                "Encrypted, and never synced. Private windows and sign-in pages are never stored.",
            ))),
            None,
        ))
        .child(group(&p, stored_rows(view)))
        .child(header(
            &p,
            "Which pages",
            Some(SharedString::new_static(t(if allows {
                "Only allowed pages are stored, except blocked ones. Pages that no longer fit are deleted."
            } else {
                "Every page is stored except blocked ones. Allow a page to store only allowed pages."
            }))),
            None,
        ))
        .child(group(&p, rules))
        .child(
            div()
                .debug_selector(|| "history-index-note".into())
                .mt(px(space::S))
                .text_size(px(type_size::caption()))
                .text_color(color)
                .child(note),
        )
        .into_any_element()
}
