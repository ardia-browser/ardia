use std::collections::HashMap;

use futures::channel::oneshot::Sender;
use serde_json::Value;

use super::MockUiHost;
use crate::settings::data::SettingsQuery;

#[derive(Default)]
pub(super) struct Settings {
    pub(super) values: HashMap<SettingsQuery, Value>,
    pub(super) revisions: HashMap<SettingsQuery, u64>,
    revision: u64,
    pub(super) daily_count_disabled: bool,
    replies: Vec<(String, Result<Value, String>)>,
    pub(super) held: Option<Vec<Sender<Result<Value, String>>>>,
}

impl MockUiHost {
    pub fn set_settings_value(&self, query: SettingsQuery, value: Value) {
        let settings = &mut self.recorded.lock().settings;
        settings.revision += 1;
        let revision = settings.revision;
        settings.revisions.insert(query.clone(), revision);
        settings.values.insert(query, value);
    }

    pub fn reply_to_settings(&self, variant: &str, value: Value) {
        self.recorded
            .lock()
            .settings
            .replies
            .push((variant.to_owned(), Ok(value)));
    }

    pub fn refuse_settings(&self, variant: &str, problem: &str) {
        self.recorded
            .lock()
            .settings
            .replies
            .push((variant.to_owned(), Err(problem.to_owned())));
    }

    pub(super) fn take_settings_reply(&self, variant: &str) -> Option<Result<Value, String>> {
        let settings = &mut self.recorded.lock().settings;
        let at = settings
            .replies
            .iter()
            .position(|(name, _)| name == variant)?;
        Some(settings.replies.remove(at).1)
    }

    pub fn hold_settings(&self) {
        self.recorded.lock().settings.held = Some(Vec::new());
    }

    pub fn answer_held_settings(&self, at: usize, answer: Result<Value, String>) {
        if let Some(held) = &mut self.recorded.lock().settings.held {
            let _ = held.remove(at).send(answer);
        }
    }
}
