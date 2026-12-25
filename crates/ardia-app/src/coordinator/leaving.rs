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

#[derive(Debug)]
pub struct OpenQuestion {
    reply: Reply<bool>,
    pub(crate) shown: bool,
}

pub(super) enum Answer {
    Leaves,
    Stays,
    Silent(SilentPage),
}

pub(super) struct SilentPage {
    tab: TabId,
    page: EngineTabId,
    reply: Reply<bool>,
}

fn answer(reply: ardia_engine::EngineResult<bool>) -> Answer {
    if reply.unwrap_or(true) {
        Answer::Leaves
    } else {
        Answer::Stays
    }
}

pub(super) async fn ask_page(
    me: &Weak<AppCoordinator>,
    engine: &Arc<dyn BrowserEngine>,
    tab: &TabId,
    page: EngineTabId,
) -> Answer {
    let Some(app) = me.upgrade() else {
        return Answer::Leaves;
    };
    let mut reply = app
        .take_open_question(page)
        .unwrap_or_else(|| engine.ask_before_leaving(page));
    let clock = app.clock();
    drop(app);
    let limit = std::pin::pin!(clock.sleep("page leave answer", ANSWER_LIMIT));
    if let Either::Left((given, _)) = select(&mut reply, limit).await {
        return answer(given);
    }
    if question_shown(me, page) {
        return answer(reply.await);
    }
    let tab = tab.clone();
    Answer::Silent(SilentPage { tab, page, reply })
}

pub(super) async fn end_silent_pages(
    me: &Weak<AppCoordinator>,
    engine: &Arc<dyn BrowserEngine>,
    pages: &mut Vec<SilentPage>,
    closes_with_them: impl Fn(&AppCoordinator) -> Option<Vec<TabId>>,
) -> Option<TabId> {
    let tasks = loop {
        let tasks = engine.call_service("ac_tasks_list", "", "{}").await;
        let mut waited = false;
        let mut index = 0;
        while let Some(silent) = pages.get_mut(index) {
            let mut given = silent.reply.try_take();
            if given.is_none() && question_shown(me, silent.page) {
                given = Some((&mut silent.reply).await);
                waited = true;
            }
            match given.map(answer) {
                None => index += 1,
                Some(Answer::Stays) => return Some(pages.remove(index).tab),
                Some(_) => drop(pages.remove(index)),
            }
        }
        if !waited {
            break tasks;
        }
    };
    let app = me.upgrade()?;
    let close_together = closes_with_them(&app)?;
    let pages = std::mem::take(pages);
    let session = |page: EngineTabId| {
        engine
            .tab_info(page)
            .ok()
            .map(|info| i64::from(info.tab_id))
    };
    let closing: Vec<i64> = pages
        .iter()
        .filter_map(|silent| session(silent.page))
        .collect();
    let leaving: Vec<EngineTabId> = {
        let bridge = app.bridge.lock();
        let together = close_together
            .iter()
            .filter_map(|tab| bridge.tabs.by_left(tab));
        bridge
            .closing_tabs
            .iter()
            .chain(together)
            .copied()
            .collect()
    };
    let going: Vec<i64> = leaving
        .into_iter()
        .filter_map(session)
        .chain(closing.iter().copied())
        .collect();
    let own = tasks.map_or_else(
        |_| Vec::new(),
        |tasks| processes_of_only(&tasks, &closing, &going),
    );
    let tabs: Vec<&TabId> = pages.iter().map(|silent| &silent.tab).collect();
    log::warn!("{tabs:?} don't answer, so their processes end: {own:?}");
    for process in own {
        end_process(process);
    }
    None
}

fn question_shown(me: &Weak<AppCoordinator>, page: EngineTabId) -> bool {
    me.upgrade()
        .is_some_and(|app| app.leave_question_shown(page))
}

impl AppCoordinator {
    pub(super) fn keep_open_questions(&self, pages: Vec<SilentPage>) {
        for SilentPage { page, reply, .. } in pages {
            let shown = self.leave_question_shown(page);
            let question = OpenQuestion { reply, shown };
            self.bridge.lock().open_questions.insert(page, question);
        }
    }

    fn take_open_question(&self, page: EngineTabId) -> Option<Reply<bool>> {
        let mut bridge = self.bridge.lock();
        let mut open = bridge.open_questions.remove(&page)?;
        if open.reply.try_take().is_some() {
            return None;
        }
        if open.shown {
            bridge.leave_states.insert(page, LeaveState::Prompting);
        }
        Some(open.reply)
    }

    fn leave_question_shown(&self, page: EngineTabId) -> bool {
        let coming = self.event_in_flight(&EngineEvent::ActivationRequested {
            tab: page,
            reason: "page".into(),
            from_other_app: false,
        });
        coming || self.bridge.lock().leave_states.get(&page) == Some(&LeaveState::Prompting)
    }
}

fn processes_of_only(tasks: &Value, closing: &[i64], going: &[i64]) -> Vec<u32> {
    let mut processes: HashMap<u32, (bool, bool)> = HashMap::new();
    for task in tasks["tasks"].as_array().into_iter().flatten() {
        let Some(process) = task["pid"].as_u64().and_then(|pid| u32::try_from(pid).ok()) else {
            continue;
        };
        let (own, shared) = processes.entry(process).or_default();
        for tab in task["tabIds"].as_array().into_iter().flatten() {
            let Some(tab) = tab.as_i64() else {
                continue;
            };
            *own |= closing.contains(&tab) && task["type"] == "renderer";
            *shared |= !going.contains(&tab);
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
