use super::profiles::refused;
use super::*;
use crate::control_approvals::Access;
use crate::ipc::ControlError;
use ardia_crypto::{Backend, Crypto};
use ardia_ui::settings::data::SettingsQuery;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use serde_json::{Value, json};
use std::time::Instant;

pub(super) struct LiveConnection {
    pub(super) challenge: Option<(String, std::time::Instant)>,
    pub(super) grant: Grant,
    pub(super) endpoint_data: Option<String>,
    pub(super) once: HashSet<String>,
    pub(super) issued_token: bool,
    pub(super) retired: bool,
    pub(super) peer: PeerHandle,
}

impl LiveConnection {
    pub(super) fn new(grant: Grant, peer: PeerHandle) -> Self {
        Self {
            grant,
            peer,
            challenge: None,
            endpoint_data: None,
            once: HashSet::new(),
            issued_token: false,
            retired: false,
        }
    }

    pub(super) fn retire(&mut self) {
        self.retired = true;
        self.peer.hang_up();
    }

    pub(super) fn principal(&self) -> Option<&str> {
        self.grant
            .scoped
            .as_ref()
            .map(|entry| entry.key.as_str())
            .or(self.grant.key.as_deref())
    }

    fn awaiting_agent(&self) -> bool {
        !self.retired
            && self
                .grant
                .scoped
                .as_ref()
                .is_some_and(|a| matches!(a.access, Access::Agents(_)) && a.live(now_seconds()))
    }
}

fn field<const N: usize>(value: &Value) -> Result<[u8; N], ControlError> {
    let raw = value
        .as_str()
        .filter(|s| s.len() == (N * 8).div_ceil(6))
        .ok_or_else(refused)?;
    URL_SAFE_NO_PAD
        .decode(raw)
        .ok()
        .and_then(|bytes| bytes.try_into().ok())
        .ok_or_else(refused)
}

impl AppCoordinator {
    pub(crate) fn agent_access(
        &self,
        connection: u64,
        method: &str,
        params: &Value,
    ) -> Result<Value, ControlError> {
        self.control_admits(connection, method)?;
        let gate = self.control_gate();
        let _changing = gate.approvals_changing.lock();
        let (parent, message) = {
            let mut state = gate.state.lock();
            let live = state
                .live
                .get_mut(&connection)
                .filter(|l| l.awaiting_agent())
                .ok_or_else(refused)?;
            if method == "access.challenge" {
                if !params.is_null() && !params.as_object().is_some_and(|p| p.is_empty()) {
                    return Err(refused());
                }
                let message = format!("ardia-agent-v1:{}", uuid::Uuid::new_v4());
                live.challenge = Some((message.clone(), Instant::now()));
                return Ok(json!({"challenge":message}));
            }
            let (challenge, start) = live.challenge.take().ok_or_else(refused)?;
            if method != "access.identify"
                || start.elapsed() >= Duration::from_secs(60)
                || !params.as_object().is_some_and(|p| p.len() == 2)
            {
                return Err(refused());
            }
            (live.grant.key.clone().ok_or_else(refused)?, challenge)
        };
        let public = field::<32>(&params["publicKey"])?;
        let signature = field::<64>(&params["signature"])?;
        if !Backend::ed25519_verify(&public, message.as_bytes(), &signature) {
            return Err(refused());
        }
        let id = URL_SAFE_NO_PAD.encode(public);
        let dir = self.config.data_dir.as_deref().ok_or_else(refused)?;
        let (entry, new) = crate::control_approvals::bind_agent(dir, &parent, &id, now_seconds())
            .ok_or_else(refused)?;
        let mut state = gate.state.lock();
        let live = state
            .live
            .get_mut(&connection)
            .filter(|l| l.awaiting_agent() && l.grant.key.as_deref() == Some(&parent))
            .ok_or_else(refused)?;
        live.grant.scoped = Some(entry);
        drop(state);
        if new {
            self.post(|me| me.refresh_settings_values(vec![SettingsQuery::ControlApprovals]));
        }
        Ok(json!({"publicKey":id,"new":new}))
    }
}

#[cfg(all(test, unix))]
#[path = "agent_tests.rs"]
mod tests;
