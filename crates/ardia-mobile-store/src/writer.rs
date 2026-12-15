use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, SyncSender};
use std::thread::JoinHandle;
use std::time::Duration;

use parking_lot::Mutex;
use rusqlite::{Connection, Transaction, TransactionBehavior};

use crate::error::{StoreError, StoreResult};

type Job = Box<dyn FnOnce(StoreResult<&mut Connection>) + Send>;
type BatchStep = Box<dyn Fn(&Transaction<'_>) -> StoreResult<()> + Send>;
pub(crate) type OnError = Arc<dyn Fn(&StoreError) + Send + Sync>;
type Reply = SyncSender<StoreResult<()>>;

struct Place(Arc<AtomicUsize>);

impl Place {
    fn take(queued: &Arc<AtomicUsize>, bounded: bool) -> StoreResult<Self> {
        let before = queued.fetch_add(1, Ordering::AcqRel);
        let place = Self(Arc::clone(queued));
        if bounded && before >= MOST_PENDING_STEPS {
            return Err(backlogged());
        }
        Ok(place)
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

struct Queued {
    key: Option<String>,
    step: BatchStep,
    _place: Place,
}

enum Message {
    Run(Job),
    Batch(Queued),
    Flush(Reply),
    Close(Reply),
}

const FIRST_RETRY: Duration = Duration::from_millis(100);
const LONGEST_RETRY: Duration = Duration::from_secs(2);
const MOST_ATTEMPTS: u32 = 5;
pub(crate) const MOST_PENDING_STEPS: usize = 4096;
const MOST_RESTARTS: u32 = 8;

pub struct Writer {
    sender: Mutex<Option<Sender<Message>>>,
    thread: Mutex<Option<JoinHandle<()>>>,
    closed: Arc<AtomicBool>,
    queued: Arc<AtomicUsize>,
}

fn waits(error: &StoreError) -> bool {
    matches!(
        error,
        StoreError::Busy
            | StoreError::Full
            | StoreError::ProtectedDataUnavailable
            | StoreError::Io(_)
    )
}

fn backlogged() -> StoreError {
    StoreError::Backlogged {
        limit: u64::try_from(MOST_PENDING_STEPS).unwrap_or(u64::MAX),
    }
}

fn is_terminal(error: &StoreError) -> bool {
    matches!(error, StoreError::Corrupt)
}

fn guarded<T>(work: impl FnOnce() -> StoreResult<T>) -> StoreResult<T> {
    catch_unwind(AssertUnwindSafe(work)).unwrap_or(Err(StoreError::Panicked))
}

fn commit_steps(conn: &mut Connection, steps: &[Queued]) -> StoreResult<()> {
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    for queued in steps {
        guarded(|| (queued.step)(&tx))?;
    }
    tx.commit()?;
    Ok(())
}

struct Pending {
    steps: Vec<Queued>,
    attempts: u32,
    reported: bool,
    on_error: OnError,
}

impl Pending {
    fn new(on_error: OnError) -> Self {
        Self {
            steps: Vec::new(),
            attempts: 0,
            reported: false,
            on_error,
        }
    }

    fn report(&self, error: &StoreError) {
        let on_error = &self.on_error;
        let _ = catch_unwind(AssertUnwindSafe(|| on_error(error)));
    }

    fn push(&mut self, queued: Queued) {
        if queued.key.is_some()
            && let Some(earlier) = self.steps.iter().position(|step| step.key == queued.key)
        {
            self.steps.remove(earlier);
        }
        self.steps.push(queued);
    }

    fn retry_after(&self) -> Option<Duration> {
        if self.steps.is_empty() || self.attempts == 0 {
            return None;
        }
        let doublings = self.attempts.saturating_sub(1).min(16);
        Some(
            FIRST_RETRY
                .saturating_mul(1 << doublings)
                .min(LONGEST_RETRY),
        )
    }

    fn settle(&mut self) {
        self.attempts = 0;
        self.reported = false;
    }

    fn commit(&mut self, conn: &mut Connection, isolate_now: bool) -> StoreResult<()> {
        if self.steps.is_empty() {
            return Ok(());
        }
        let error = match commit_steps(conn, &self.steps) {
            Ok(()) => {
                self.steps.clear();
                self.settle();
                return Ok(());
            }
            Err(error) => error,
        };
        if is_terminal(&error) {
            self.steps.clear();
            return Err(error);
        }
        self.attempts = self.attempts.saturating_add(1);
        if !self.reported {
            self.reported = true;
            self.report(&error);
        }
        if isolate_now || self.attempts >= MOST_ATTEMPTS {
            return self.isolate(conn);
        }
        Err(error)
    }

    fn isolate(&mut self, conn: &mut Connection) -> StoreResult<()> {
        let mut kept = Vec::new();
        let mut first_lost = None;
        let mut first_waiting = None;
        let mut steps = std::mem::take(&mut self.steps).into_iter();
        while let Some(step) = steps.next() {
            match commit_steps(conn, std::slice::from_ref(&step)) {
                Ok(()) => {}
                Err(error) if is_terminal(&error) => return Err(error),
                Err(error) if waits(&error) => {
                    first_waiting = Some(error);
                    kept.push(step);
                    kept.extend(steps);
                    break;
                }
                Err(error) => {
                    first_lost.get_or_insert(error);
                }
            }
        }
        self.steps = kept;
        if let Some(lost) = &first_lost {
            self.report(lost);
        }
        match (first_waiting, first_lost) {
            (Some(waiting), _) => Err(waiting),
            (None, Some(lost)) => {
                self.settle();
                Err(lost)
            }
            (None, None) => {
                self.settle();
                Ok(())
            }
        }
    }
}

enum Exit {
    Closed(Reply),
    Disconnected,
    Failed(StoreError),
}

fn next_batch(receiver: &Receiver<Message>, wait: Option<Duration>) -> Option<Vec<Message>> {
    let first = match wait {
        Some(wait) => match receiver.recv_timeout(wait) {
            Ok(message) => Some(message),
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => return None,
        },
        None => Some(receiver.recv().ok()?),
    };
    let mut messages: Vec<Message> = first.into_iter().collect();
    messages.extend(receiver.try_iter());
    Some(messages)
}

fn run_job(conn: &mut Connection, pending: &mut Pending, job: Job) -> Option<StoreError> {
    match pending.commit(conn, true) {
        Err(error) if is_terminal(&error) => {
            job(Err(error.clone()));
            Some(error)
        }
        Err(error) if !pending.steps.is_empty() => {
            job(Err(error));
            None
        }
        _ => {
            if catch_unwind(AssertUnwindSafe(|| job(Ok(&mut *conn)))).is_err() {
                pending.report(&StoreError::Panicked);
            }
            None
        }
    }
}

fn run_loop(conn: &mut Connection, receiver: &Receiver<Message>, pending: &mut Pending) -> Exit {
    loop {
        let Some(messages) = next_batch(receiver, pending.retry_after()) else {
            return Exit::Disconnected;
        };
        for message in messages {
            match message {
                Message::Batch(step) => pending.push(step),
                Message::Run(job) => {
                    if let Some(error) = run_job(conn, pending, job) {
                        return Exit::Failed(error);
                    }
                }
                Message::Flush(reply) => {
                    let result = pending.commit(conn, true);
                    let terminal = result.as_ref().err().filter(|e| is_terminal(e)).cloned();
                    let _ = reply.send(result);
                    if let Some(error) = terminal {
                        return Exit::Failed(error);
                    }
                }
                Message::Close(reply) => return Exit::Closed(reply),
            }
        }
        if let Err(error) = pending.commit(conn, false)
            && is_terminal(&error)
        {
            return Exit::Failed(error);
        }
    }
}

fn refuse_until_closed(receiver: &Receiver<Message>, error: &StoreError) -> Option<Reply> {
    for message in receiver {
        match message {
            Message::Batch(_) => {}
            Message::Run(job) => job(Err(error.clone())),
            Message::Flush(reply) => {
                let _ = reply.send(Err(error.clone()));
            }
            Message::Close(reply) => return Some(reply),
        }
    }
    None
}

fn finish(mut conn: Connection, pending: &mut Pending, reply: Option<Reply>) {
    let result = pending.commit(&mut conn, true);
    let _ = conn.execute_batch("PRAGMA optimize");
    let closed = conn.close().map_err(|(_, error)| StoreError::from(error));
    if let Some(reply) = reply {
        let _ = reply.send(result.and(closed));
    }
}

fn fail(conn: Connection, receiver: &Receiver<Message>, pending: &mut Pending, error: &StoreError) {
    pending.steps.clear();
    pending.report(error);
    let reply = refuse_until_closed(receiver, error);
    let _ = conn.close();
    if let Some(reply) = reply {
        let _ = reply.send(Err(error.clone()));
    }
}

fn supervise(
    mut conn: Connection,
    receiver: &Receiver<Message>,
    on_error: &OnError,
    closed: &AtomicBool,
) {
    let mut pending = Pending::new(Arc::clone(on_error));
    let mut restarts = 0;
    loop {
        let exit = catch_unwind(AssertUnwindSafe(|| {
            run_loop(&mut conn, receiver, &mut pending)
        }));
        match exit {
            Ok(Exit::Closed(reply)) => {
                closed.store(true, Ordering::Release);
                finish(conn, &mut pending, Some(reply));
                return;
            }
            Ok(Exit::Disconnected) => {
                closed.store(true, Ordering::Release);
                finish(conn, &mut pending, None);
                return;
            }
            Ok(Exit::Failed(error)) => {
                closed.store(true, Ordering::Release);
                fail(conn, receiver, &mut pending, &error);
                return;
            }
            Err(_) => {
                pending.steps.clear();
                pending.settle();
                pending.report(&StoreError::Panicked);
                restarts += 1;
                if restarts > MOST_RESTARTS {
                    closed.store(true, Ordering::Release);
                    fail(conn, receiver, &mut pending, &StoreError::Panicked);
                    return;
                }
            }
        }
    }
}

impl Writer {
    pub(crate) fn spawn(conn: Connection, on_error: OnError) -> StoreResult<Self> {
        let (sender, receiver) = mpsc::channel();
        let closed = Arc::new(AtomicBool::new(false));
        let thread_closed = Arc::clone(&closed);
        let thread = std::thread::Builder::new()
            .name("ardia-store-writer".into())
            .spawn(move || supervise(conn, &receiver, &on_error, &thread_closed))?;
        Ok(Self {
            sender: Mutex::new(Some(sender)),
            thread: Mutex::new(Some(thread)),
            closed,
            queued: Arc::new(AtomicUsize::new(0)),
        })
    }

    #[must_use]
    pub fn is_closed(&self) -> bool {
        self.closed.load(Ordering::Acquire)
    }

    fn send(&self, message: Message) -> StoreResult<()> {
        let guard = self.sender.lock();
        let sender = guard.as_ref().ok_or(StoreError::Closed)?;
        sender.send(message).map_err(|_| StoreError::Closed)
    }

    pub fn has_room(&self) -> StoreResult<()> {
        if self.queued.load(Ordering::Acquire) >= MOST_PENDING_STEPS {
            Err(backlogged())
        } else {
            Ok(())
        }
    }

    fn queue(&self, key: Option<String>, step: BatchStep, bounded: bool) -> StoreResult<()> {
        let place = Place::take(&self.queued, bounded)?;
        self.send(Message::Batch(Queued {
            key,
            step,
            _place: place,
        }))
    }

    pub fn enqueue(
        &self,
        step: impl Fn(&Transaction<'_>) -> StoreResult<()> + Send + 'static,
    ) -> StoreResult<()> {
        self.queue(None, Box::new(step), true)
    }

    pub fn enqueue_keyed(
        &self,
        key: String,
        step: impl Fn(&Transaction<'_>) -> StoreResult<()> + Send + 'static,
    ) -> StoreResult<()> {
        self.queue(Some(key), Box::new(step), false)
    }

    pub fn enqueue_admitted(
        &self,
        step: impl Fn(&Transaction<'_>) -> StoreResult<()> + Send + 'static,
    ) -> StoreResult<()> {
        self.queue(None, Box::new(step), false)
    }

    pub fn post(&self, job: impl FnOnce(&mut Connection) + Send + 'static) {
        let _ = self.send(Message::Run(Box::new(
            move |conn: StoreResult<&mut Connection>| {
                if let Ok(conn) = conn {
                    job(conn);
                }
            },
        )));
    }

    pub fn call<T: Send + 'static>(
        &self,
        work: impl FnOnce(&mut Connection) -> StoreResult<T> + Send + 'static,
    ) -> StoreResult<T> {
        let (reply, answer) = mpsc::sync_channel(1);
        self.send(Message::Run(Box::new(
            move |conn: StoreResult<&mut Connection>| {
                let _ = reply.send(conn.and_then(|conn| guarded(|| work(conn))));
            },
        )))?;
        answer.recv().map_err(|_| StoreError::Closed)?
    }

    pub fn run<T: Send + 'static>(
        &self,
        work: impl FnOnce(&Transaction<'_>) -> StoreResult<T> + Send + 'static,
    ) -> StoreResult<T> {
        self.call(move |conn| {
            let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let value = work(&tx)?;
            tx.commit()?;
            Ok(value)
        })
    }

    pub fn flush(&self) -> StoreResult<()> {
        let (reply, answer) = mpsc::sync_channel(1);
        self.send(Message::Flush(reply))?;
        answer.recv().map_err(|_| StoreError::Closed)?
    }

    pub fn close(&self) -> StoreResult<()> {
        let (reply, answer) = mpsc::sync_channel(1);
        let sent = self.send(Message::Close(reply));
        self.sender.lock().take();
        let result = match sent {
            Ok(()) => answer
                .recv()
                .map_err(|_| StoreError::Closed)
                .and_then(|r| r),
            Err(_) => Ok(()),
        };
        self.closed.store(true, Ordering::Release);
        if let Some(thread) = self.thread.lock().take() {
            let _ = thread.join();
        }
        result
    }
}

impl Drop for Writer {
    fn drop(&mut self) {
        let _ = self.close();
    }
}

#[cfg(test)]
#[path = "writer_tests.rs"]
mod tests;
