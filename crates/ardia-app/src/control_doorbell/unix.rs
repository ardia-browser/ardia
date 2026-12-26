use std::os::unix::net::UnixStream as Stream;

use super::*;

use crate::platform::doorbell_admission as platform;

impl AppCoordinator {
    pub fn admit_control_peer(
        &self,
        connection: u64,
        stream: &Stream,
        stop: &AtomicBool,
    ) -> Result<Grant, Option<Refused>> {
        use std::os::fd::AsRawFd;
        let policy = self.control_policy();
        let gate = self.control_gate();
        let instance = Grant {
            instance: true,
            ..Grant::default()
        };
        if policy.same_user_is_enough {
            return self.register_stream(&gate, connection, instance, stream);
        }
        let peers = gate.peers.lock().clone();
        let Some((peer, token)) = peers.identify(stream.as_raw_fd()) else {
            platform::refused();
            return Err(None);
        };
        if platform::launch_only(&policy, &peer, &token) {
            return self.register_stream(
                &gate,
                connection,
                Grant {
                    launch_only: true,
                    ..instance
                },
                stream,
            );
        }
        let handle = PeerHandle::capture(stream).map_err(|_| None)?;
        let result = self.admit_program(connection, peer, token, handle, stop);
        if matches!(&result,Err(Some(r)) if r.outcome == Outcome::Off) {
            platform::refused();
        }
        result
    }

    fn register_stream(
        &self,
        gate: &ControlGate,
        connection: u64,
        grant: Grant,
        stream: &Stream,
    ) -> Result<Grant, Option<Refused>> {
        let peer = PeerHandle::capture(stream).map_err(|_| None)?;
        self.register_live(gate, connection, grant, peer)
            .map_err(|outcome| Some(outcome.into()))
    }
}
