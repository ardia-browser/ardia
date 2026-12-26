use super::*;
use crate::control_peer::Verdict;
use std::sync::atomic::Ordering;

impl AppCoordinator {
    pub(super) fn admit_program(
        &self,
        connection: u64,
        peer: ControlPeer,
        token: PeerToken,
        handle: PeerHandle,
        stop: &AtomicBool,
    ) -> Result<Grant, Option<Refused>> {
        let gate = self.control_gate();
        let peers = gate.peers.lock().clone();
        let policy = self.control_policy();
        let changing = gate.approvals_changing.lock();
        let now = now_seconds();
        let approvals = self
            .config
            .data_dir
            .as_deref()
            .map(|dir| crate::control_approvals::load(dir, now));
        let damaged = approvals
            .as_ref()
            .is_some_and(|loaded| loaded.problem.is_some());
        let approvals = approvals.map(|loaded| loaded.entries).unwrap_or_default();
        let key = match policy.verdict(&peer, &approvals, now) {
            Verdict::Ardia | Verdict::SameUser => {
                return self
                    .register_live(
                        &gate,
                        connection,
                        Grant {
                            instance: true,
                            ..Grant::default()
                        },
                        handle,
                    )
                    .map_err(|o| Some(o.into()));
            }
            _ if !self.program_control_on() => {
                return Err(Some(Outcome::Off.into()));
            }
            _ if damaged => return Err(Some(Outcome::Unsaved.into())),
            Verdict::Approved(key) => {
                let carried_over = peer.approval_key().as_ref() != Some(&key);
                let until = approvals
                    .iter()
                    .find(|a| a.key == key)
                    .and_then(|a| a.until);
                let grant = Grant {
                    scoped: approvals
                        .iter()
                        .find(|a| {
                            a.key == key
                                && !matches!(a.access, crate::control_approvals::Access::Full)
                        })
                        .cloned(),
                    key: Some(key),
                    until,
                    ..Grant::default()
                };
                let registered = self
                    .register_live(&gate, connection, grant, handle)
                    .map_err(|o| Some(o.into()));
                if carried_over && registered.is_ok() {
                    ardia_telemetry::counts::count(crate::control_peer::APPROVALS_CARRIED_OVER);
                }
                return registered;
            }
            Verdict::Ask(key) => key,
        };
        log::info!(
            "control: asking whether {} ({}) may control Ardia",
            peer.name(),
            peer.signed_by()
        );
        let (sender, admitted) = std::sync::mpsc::sync_channel(1);
        let ring = {
            let mut state = gate.state.lock();
            if !self.program_control_on() {
                ardia_telemetry::counts::count("cli_socket_admissions_after_off");
                return Err(Some(Outcome::Off.into()));
            }
            let ring = state.doorbell.ring(connection, &peer, key, token, now);
            if !matches!(ring, Ring::Refused(_)) {
                state.senders.insert(connection, sender);
                state.waiting_peers.insert(connection, handle);
            }
            ring
        };
        drop(changing);
        match ring {
            Ring::Refused(outcome) => return Err(Some(Refused::hearing(outcome, &peer))),
            Ring::Joined(_) => {}
            Ring::Asked(question) => self.post(move |me| {
                let steps = me
                    .control_gate()
                    .state
                    .lock()
                    .prompts
                    .asked(question, now_seconds());
                me.run_prompt_steps(steps);
            }),
        }
        loop {
            match admitted.recv_timeout(TICK) {
                Ok(Admission::Open(grant)) => return Ok(grant),
                Ok(Admission::Refused(outcome)) => {
                    return Err(Some(Refused::hearing(outcome, &peer)));
                }
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                    return Err(Some(Outcome::Left.into()));
                }
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            }
            if stop.load(Ordering::Acquire) {
                let mut state = gate.state.lock();
                state.senders.remove(&connection);
                state.waiting_peers.remove(&connection);
                state.doorbell.leave(connection);
                drop(state);
                self.control_check(&gate, &*peers);
                return Err(Some(Outcome::Stopped.into()));
            }
            self.control_check(&gate, &*peers);
        }
    }

    fn control_check(&self, gate: &ControlGate, peers: &dyn PeerSource) {
        self.prune_left(gate);
        let ended = gate
            .state
            .lock()
            .doorbell
            .check(now_seconds(), |t| peers.alive(t));
        self.deliver(gate, ended);
    }
}
