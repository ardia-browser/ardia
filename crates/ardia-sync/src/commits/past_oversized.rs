use std::path::Path;
use std::sync::Arc;

use super::super::SyncEngine;
use super::super::store::{Durable, OpenError, StoreHandle, shared_past_oversized};
use super::{Based, Writer};

impl SyncEngine {
    pub(crate) fn store_in_use(&self) -> Option<StoreHandle> {
        let in_use = self.inner.lock().writer.handle().cloned();
        in_use.or_else(|| self.store.clone())
    }
}

impl Writer {
    pub fn problem(&self) -> Option<String> {
        self.problem.as_ref().map(ToString::to_string)
    }

    pub fn ready_for_setup(&mut self, data_dir: &Path, fs: Arc<dyn Durable>) -> Result<(), String> {
        self.consent_from(ardia_telemetry::counts::consent_in_scope());
        if !matches!(self.problem, Some(OpenError::Oversized(_))) {
            return Ok(());
        }
        let handle = shared_past_oversized(data_dir, fs).map_err(|problem| problem.to_string())?;
        {
            let store = handle.lock();
            self.at = store.head().id;
            self.based_on = Based::of(store.head());
        }
        self.store = Some(handle);
        Ok(())
    }

    pub(super) fn settle_past_oversized(&mut self, saved: bool) {
        if !matches!(self.problem, Some(OpenError::Oversized(_))) {
            return;
        }
        if saved {
            self.problem = None;
        } else if let Some(store) = self.store.take() {
            store.lock().close();
        }
    }
}

#[cfg(test)]
#[path = "past_oversized_tests.rs"]
mod tests;
