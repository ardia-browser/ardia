use std::io::{self, Read, Write};
use std::net::Shutdown;
use std::os::unix::net::UnixStream;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use super::{Open, connection};

const LEAVE_TIMEOUT: Duration = Duration::from_secs(if cfg!(test) { 60 } else { 1 });
pub(super) const MAX_LEAVING: usize = 32;

#[derive(Clone, Default)]
pub(super) struct Leaving(Arc<AtomicUsize>);

pub(super) struct Place(Leaving);

impl Leaving {
    pub(super) fn place(&self) -> Option<Place> {
        let place = Place(self.clone());
        (self.0.fetch_add(1, Ordering::AcqRel) < MAX_LEAVING).then_some(place)
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        self.0.0.fetch_sub(1, Ordering::AcqRel);
    }
}

#[must_use]
pub(super) struct Told(UnixStream);

impl Drop for Told {
    fn drop(&mut self) {
        let _ = self.0.shutdown(Shutdown::Both);
    }
}

impl Told {
    pub(super) fn after_reply(stream: UnixStream) -> Self {
        let _ = stream.shutdown(Shutdown::Write);
        Self(stream)
    }

    pub(super) fn see_out(self, _place: Place, stop: &AtomicBool, streams: &Open) {
        let connection = connection::next_id();
        let Ok(copy) = self.0.try_clone() else {
            return;
        };
        streams.lock().insert(connection, copy);
        if !stop.load(Ordering::Acquire) {
            wait_until_left(&self.0, LEAVE_TIMEOUT);
        }
        streams.lock().remove(&connection);
    }
}

pub(super) fn tell(mut stream: UnixStream, reason: &serde_json::Value) -> Told {
    let _ = writeln!(stream, "{reason}");
    Told::after_reply(stream)
}

pub(super) fn wait_until_left(mut stream: &UnixStream, limit: Duration) {
    let deadline = Instant::now() + limit;
    let mut unread = [0; 4096];
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() || stream.set_read_timeout(Some(left)).is_err() {
            return;
        }
        match stream.read(&mut unread) {
            Ok(0) => return,
            Ok(_) => {}
            Err(problem) if problem.kind() == io::ErrorKind::Interrupted => {}
            Err(_) => return,
        }
    }
}
