use ardia_sync_merge::{Listing, Transport, TransportError};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ChainStatus {
    Ok,
    Missing,
    Unavailable,
}

pub trait Host {
    fn chain_status(&self) -> ChainStatus;
    fn read(&self, scope: &str, known: &[String]) -> Result<Listing, TransportError>;
    fn write(&self, scope: &str, payload: &str) -> Result<String, TransportError>;
    fn remove(&self, scope: &str, ids: &[String]) -> Result<(), TransportError>;
    fn persist_journal(&self, scope: &str, batches: &[String]) -> Result<(), TransportError>;
    fn save_state(&self, json: &str, seqs: &BTreeMap<String, u64>) -> bool;
}

pub(crate) struct HostTransport<'a> {
    pub host: &'a dyn Host,
}

impl Transport for HostTransport<'_> {
    fn write(&self, scope: &str, payload: &str) -> Result<String, TransportError> {
        self.host.write(scope, payload)
    }

    fn read(&self, scope: &str, known: &[String]) -> Result<Listing, TransportError> {
        self.host.read(scope, known)
    }

    fn remove(&self, scope: &str, ids: &[String]) -> Result<(), TransportError> {
        self.host.remove(scope, ids)
    }
}
