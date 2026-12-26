use std::collections::BTreeMap;

use gpui::{AnyElement, Context, ParentElement, SharedString};
use serde_json::Value;

use crate::msg::Msg;
use crate::primitives::controls::{IconButton, PushButton};
use crate::primitives::icons::Icon;
use crate::settings::SettingsWindowView;
use crate::settings::data::SettingsCall;
use crate::settings::subpages::{COMMAND, TitleLine, row, tagged};

#[derive(Clone, Debug, PartialEq)]
pub struct ControlApproval {
    pub separate_agents: bool,
    pub rules: Option<Value>,
    pub key: String,
    pub name: String,
    pub signed_by: String,
    pub until_ms: Option<f64>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ControlApprovals {
    pub approvals: Vec<ControlApproval>,
    pub problem: Option<String>,
    pub doorbell: bool,
}

pub const ALLOWED_PROGRAMS_BASE: &str = "A program that isn't part of Ardia asks before it can control Ardia. The ones you allowed for 30 minutes or always are listed here.";

fn text(value: &Value, key: &str) -> String {
    value
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned()
}

pub fn control_approvals_of(value: &Value) -> ControlApprovals {
    ControlApprovals {
        approvals: value
            .get("approvals")
            .or(Some(value))
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|row| {
                let key = text(row, "key");
                (!key.is_empty()).then(|| ControlApproval {
                    separate_agents: row.pointer("/access/agents").and_then(Value::as_bool)
                        == Some(true),
                    rules: row.pointer("/access/profiles").cloned(),
                    key,
                    name: text(row, "name"),
                    signed_by: text(row, "signedBy"),
                    until_ms: row.get("until").and_then(Value::as_f64),
                })
            })
            .collect(),
        problem: Some(text(value, "problem")).filter(|p| !p.is_empty()),
        doorbell: value
            .get("doorbell")
            .and_then(Value::as_bool)
            .unwrap_or(true),
    }
}

pub fn approval_line(approval: &ControlApproval, now_ms: f64) -> String {
    let tail = match approval.until_ms {
        Some(until) if until <= now_ms => "Expired".to_owned(),
        Some(until) => {
            let minutes = (((until - now_ms) / 60_000.0).ceil() as i64).max(1);
            if minutes == 1 {
                "Allowed for 1 more minute".to_owned()
            } else {
                format!("Allowed for {minutes} more minutes")
            }
        }
        None if approval.separate_agents => "Separate agents".to_owned(),
        None if approval.rules.is_some() => "Selected profiles only".to_owned(),
        None => "Always allowed".to_owned(),
    };
    format!("{} · {tail}", approval.signed_by)
}

pub fn allowed_programs_note(approvals: &ControlApprovals) -> Option<String> {
    if let Some(problem) = &approvals.problem {
        return Some(problem.clone());
    }
    if !approvals.doorbell {
        return Some(format!(
            "{ALLOWED_PROGRAMS_BASE} This test instance lets every program of yours in without asking."
        ));
    }
    if approvals.approvals.is_empty() {
        return Some(format!("{ALLOWED_PROGRAMS_BASE} You haven't allowed any."));
    }
    None
}

fn sub(text: impl std::fmt::Display) -> Msg {
    Msg::Command(SharedString::from(format!("{COMMAND}{text}")))
}

fn button(view: &SettingsWindowView, id: String, label: &'static str, msg: Msg) -> PushButton {
    PushButton::new(gpui::ElementId::Name(id.into()), label, &view.look.p)
        .on_click(view.emit.click(msg))
}

pub(crate) fn program_rows(
    view: &SettingsWindowView,
    approval: ControlApproval,
    now: f64,
) -> Vec<AnyElement> {
    let p = view.look.p;
    let command = |data: Option<&str>, rule: &str| {
        let payload = serde_json::json!([approval.key, data, rule]);
        sub(format_args!("approval:scope:{payload}"))
    };
    let mut rows = vec![tagged(
        format!("approval:{}", approval.key),
        row(format!("approval:{}", approval.key), &p)
            .title_line(approval.name.clone())
            .description(approval_line(&approval, now))
            .child(
                IconButton::new(
                    SharedString::from(format!("approval-remove:{}", approval.key)),
                    Icon::Trash,
                    &p,
                )
                .size(ardia_theme::tokens::icon_button::M)
                .tooltip("Remove", &p)
                .on_click(
                    view.emit
                        .click(sub(format_args!("approval:revoke:{}", approval.key))),
                ),
            ),
    )];
    if approval.separate_agents {
        let id = format!("agents:{}", approval.key);
        let item = row(id.clone(), &p)
            .title_line("Verify each agent")
            .description(
                "Match each connected agent's public key below. New agents have no profile access.",
            );
        rows.push(tagged(id, item));
        return rows;
    }
    if !approval.key.starts_with("agent:") {
        let id = format!("agents:{}", approval.key);
        let item = row(id.clone(), &p)
            .title_line("Agent permissions")
            .description("Disconnect this program and replace its rules. Each agent needs a compatible client and its own key.")
            .child(button(view, id.clone(), "Separate agents", command(None, "agents")));
        rows.push(tagged(id, item));
    }
    if let Some(rules) = approval.rules {
        let mut groups = BTreeMap::<String, Vec<String>>::new();
        for profile in view
            .state
            .profiles
            .values()
            .filter(|p| !p.id.is_incognito())
        {
            groups
                .entry(ardia_state::profiles::chromium_profile_folder(
                    &profile.engine_profile(),
                ))
                .or_default()
                .push(profile.name.clone());
        }
        for (data, names) in groups {
            let id = format!("scope:{}:{data}", approval.key);
            let selected = rules.get(&data).and_then(Value::as_str).unwrap_or("deny");
            let mut item = row(id.clone(), &p)
                .title_line(names.join(" · "))
                .description(format!("{} · {selected}", approval.name));
            for (rule, label) in [("deny", "Deny"), ("ask", "Ask"), ("always", "Always")] {
                item = item.child(button(
                    view,
                    format!("{id}:{rule}"),
                    label,
                    command(Some(&data), rule),
                ));
            }
            rows.push(tagged(id, item));
        }
    } else {
        let id = format!("limit:{}", approval.key);
        let item = row(id.clone(), &p)
            .title_line("All profiles")
            .description(
                "Disconnect this program and deny all profiles until you choose which to allow.",
            )
            .child(button(
                view,
                id.clone(),
                "Limit access",
                command(None, "limit"),
            ));
        rows.push(tagged(id, item));
    }
    rows
}

pub(crate) fn run_scope(
    view: &mut SettingsWindowView,
    encoded: &str,
    cx: &mut Context<SettingsWindowView>,
) {
    if let Ok((key, data, rule)) = serde_json::from_str::<(String, Option<String>, String)>(encoded)
    {
        let reply = view
            .host
            .settings_call(SettingsCall::ProfileAccess(key, data, rule));
        cx.spawn(async move |this, cx| {
            let _ = reply.await;
            let _ = this.update(cx, |_, cx| cx.notify());
        })
        .detach();
    }
}
