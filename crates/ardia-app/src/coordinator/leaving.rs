use std::collections::HashMap;
use std::sync::{Arc, Weak};
use std::time::Duration;

use ardia_engine::{BrowserEngine, EngineEvent, EngineTabId, Reply};
use ardia_state::TabId;
use futures::future::{Either, select};
use serde_json::Value;

use super::{AppCoordinator, LeaveState};

#[cfg(test)]
mod tests;

const ANSWER_LIMIT: Duration = Duration::from_secs(2);

pub(super) async fn page_leaves(
    me: &Weak<AppCoordinator>,
    engine: &Arc<dyn BrowserEngine>,
    tab: &TabId,
    page: EngineTabId,
) -> bool {
    let mut reply = engine.ask_before_leaving(page);
    if let Some(leaves) = answered_in_time(me, &mut reply, page).await {
        return leaves;
    }
    let session = engine.tab_info(page).map(|info| info.tab_id);
    let tasks = engine.call_service("ac_tasks_list", "", "{}").await;
    if let (Ok(session), Ok(tasks), Some(me)) = (session, tasks, me.upgrade())
        && !me.leave_question_shown(page)
    {
        let mut others = me.session_tab_map();
        others.remove(&i64::from(session));
        let own = processes_of_only(&tasks, i64::from(session), |tab| others.contains_key(&tab));
        log::warn!("{tab}'s page doesn't answer, so its processes end: {own:?}");
        for process in own {
            end_process(process);
        }
    }
    answered_in_time(me, &mut reply, page).await.unwrap_or(true)
}

async fn answered_in_time(
    me: &Weak<AppCoordinator>,
    reply: &mut Reply<bool>,
    page: EngineTabId,
) -> Option<bool> {
    let clock = me.upgrade()?.clock();
    let limit = std::pin::pin!(clock.sleep("page leave answer", ANSWER_LIMIT));
    if let Either::Left((answer, _)) = select(&mut *reply, limit).await {
        return Some(answer.unwrap_or(true));
    }
    if me.upgrade()?.leave_question_shown(page) {
        return Some(reply.await.unwrap_or(true));
    }
    None
}

impl AppCoordinator {
    fn leave_question_shown(&self, page: EngineTabId) -> bool {
        let coming = self.event_in_flight(&EngineEvent::ActivationRequested {
            tab: page,
            reason: "page".into(),
            from_other_app: false,
        });
        coming || self.bridge.lock().leave_states.get(&page) == Some(&LeaveState::Prompting)
    }
}

fn processes_of_only(tasks: &Value, page: i64, is_other: impl Fn(i64) -> bool) -> Vec<u32> {
    let mut processes: HashMap<u32, (bool, bool)> = HashMap::new();
    for task in tasks["tasks"].as_array().into_iter().flatten() {
        let Some(process) = task["pid"].as_u64().and_then(|pid| u32::try_from(pid).ok()) else {
            continue;
        };
        let (own, shared) = processes.entry(process).or_default();
        for tab in task["tabIds"].as_array().into_iter().flatten() {
            let tab = tab.as_i64();
            *own |= tab == Some(page) && task["type"] == "renderer";
            *shared |= tab.is_some_and(&is_other);
        }
    }
    let mut own: Vec<u32> = processes
        .into_iter()
        .filter(|(process, (own, shared))| {
            *own && !shared && *process > 1 && *process != std::process::id()
        })
        .map(|(process, _)| process)
        .collect();
    own.sort_unstable();
    own
}

#[cfg(not(test))]
use crate::platform::ending::end_child as end_process;

#[cfg(test)]
thread_local! {
    static ENDED: std::cell::RefCell<Vec<u32>> = const { std::cell::RefCell::new(Vec::new()) };
}

#[cfg(test)]
fn end_process(pid: u32) -> bool {
    ENDED.with_borrow_mut(|ended| ended.push(pid));
    true
}
