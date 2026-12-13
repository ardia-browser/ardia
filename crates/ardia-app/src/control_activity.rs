use crate::coordinator::AppCoordinator;
use crate::ipc::ControlError;
use ardia_state::{GroupId, TabId};
use ardia_ui::group_activity::{Activity, Phase};
use ardia_ui::host_data::HostTopics;
use serde_json::{Value, json};
use std::sync::Arc;

pub const METHOD: crate::control_protocol::MethodSpec = crate::control_protocol::MethodSpec {
    name: "groups.activity",
    area: "tabs",
    mutates: true,
    description: "Publish a plan and tab actions on a normal group. Check status before each operation and stop when no longer working.",
    params: || {
        json!({"type":"object","properties":{
            "group":{"type":"string"}, "session":{"type":"string","pattern":"^[A-Za-z0-9._-]{1,64}$"},
            "op":{"type":"string","enum":["start","step","status","finish","stop"]},
            "plan":{"type":"string","maxLength":2048},"action":{"type":"string","maxLength":240},"tab":{"type":"string"}
        },"required":["group","session","op"],"additionalProperties":false})
    },
    result: "{status}",
};

fn invalid(message: &str) -> ControlError {
    ControlError::new("invalid_params", message)
}

fn checked(text: &str, limit: usize) -> Result<String, ControlError> {
    let text = text.trim();
    if text.is_empty()
        || text.chars().count() > limit
        || text.chars().any(|ch| ch.is_control() && ch != '\n')
    {
        return Err(invalid("Supply nonempty text within the method limits."));
    }
    Ok(text.to_owned())
}

impl AppCoordinator {
    pub(crate) fn control_activity(&self, params: &Value) -> Result<Value, ControlError> {
        let field = |k: &str| params[k].as_str().unwrap_or_default();
        let state = self.store().snapshot();
        let id = field("group");
        let group = state
            .group(id)
            .filter(|_| crate::control_workspace::is_eligible_group(&state, id))
            .ok_or_else(|| invalid("Choose a group in a normal window."))?;
        let session = field("session");
        let op = field("op");
        let mut bridge = self.bridge.lock();
        let current = bridge.activities.get(&group.id);
        if op == "start" {
            if current.is_some() {
                return Err(invalid("Dismiss the existing activity first."));
            }
            let plan = checked(field("plan"), 2048)?;
            let activities = Arc::make_mut(&mut bridge.activities);
            activities.retain(|key, _| state.group(key.as_str()).is_some());
            if activities.len() >= 32 {
                return Err(invalid("Dismiss an activity first."));
            }
            activities.insert(
                group.id.clone(),
                Activity {
                    session: session.to_owned(),
                    plan,
                    phase: Phase::Working,
                    steps: Vec::new(),
                },
            );
        } else {
            let Some(activity) = current.filter(|a| a.session == session) else {
                return Ok(json!({"status":"dismissed"}));
            };
            if op == "status" || activity.phase != Phase::Working {
                return Ok(json!({"status":activity.phase.label().to_lowercase()}));
            }
            let activity = Arc::make_mut(&mut bridge.activities)
                .get_mut(&group.id)
                .unwrap();
            match op {
                "step" => {
                    let tab = TabId::new(field("tab"));
                    if !group.tab_ids.contains(&tab) {
                        return Err(invalid("Choose a tab in this group."));
                    }
                    let action = checked(field("action"), 240)?;
                    if activity.steps.len() == 64 {
                        activity.steps.remove(0);
                    }
                    activity.steps.push((tab, action));
                }
                "stop" => activity.phase = Phase::Stopped,
                "finish" => activity.phase = Phase::Complete,
                _ => return Err(invalid("Unknown activity operation.")),
            }
        }
        let phase = bridge.activities[&group.id].phase;
        drop(bridge);
        self.signal.emit(HostTopics::GROUP_ACTIVITY);
        Ok(json!({"status":phase.label().to_lowercase()}))
    }

    pub(crate) fn end_group_activity(&self, group: &GroupId, session: &str, dismiss: bool) {
        let mut bridge = self.bridge.lock();
        let activities = Arc::make_mut(&mut bridge.activities);
        if let Some(activity) = activities.get_mut(group).filter(|a| a.session == session) {
            if dismiss {
                activities.remove(group);
            } else if activity.phase == Phase::Working {
                activity.phase = Phase::Stopped;
            }
        }
        drop(bridge);
        self.signal.emit(HostTopics::GROUP_ACTIVITY);
    }
}
