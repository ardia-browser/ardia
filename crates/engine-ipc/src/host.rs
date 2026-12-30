use std::collections::VecDeque;
use std::io;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, TryRecvError, TrySendError, sync_channel};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use telemetry::engine_process::{EngineProcessEvent, note_engine_process};
use telemetry::scope::Carried;

use crate::client::{EngineClient, HostSide, OutboundCommand, connect};
use crate::epoch::{EngineEpoch, Stamped};
use crate::health;
use crate::message::{EngineEvent, LossReason, ShellMessage};
use crate::process::{EngineChannel, EngineLaunch, EngineProcess};
use crate::supervisor::{
    KillReason, Supervisor, SupervisorAction, SupervisorConfig, SupervisorInput, SupervisorState,
};
use crate::teardown::{KillTree, Teardown, TeardownError};

mod intake;
mod ledger;
mod swap;
#[cfg(test)]
pub(crate) mod tests;

use crate::client::swap::Request;
use intake::{Intake, deliver_loop, read_loop, write_loop};
use ledger::{Ledger, locked};
use swap::Handover;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HostConfig {
    pub supervisor: SupervisorConfig,
    pub command_capacity: usize,
    pub event_capacity: usize,
    pub backlog_capacity: usize,
    pub writer_capacity: usize,
    pub poll_interval: Duration,
}

impl Default for HostConfig {
    fn default() -> Self {
        Self {
            supervisor: SupervisorConfig::default(),
            command_capacity: 256,
            event_capacity: 1024,
            backlog_capacity: 4096,
            writer_capacity: 256,
            poll_interval: Duration::from_millis(2),
        }
    }
}

const MAX_PENDING_LIFECYCLE: usize = 256;
const DELIVERY_RETRY: Duration = Duration::from_millis(1);
const LAST_WORDS: Duration = Duration::from_millis(250);

#[derive(Clone, Copy)]
struct Clock {
    origin: Instant,
}

impl Clock {
    fn now_ms(self) -> u64 {
        u64::try_from(self.origin.elapsed().as_millis()).unwrap_or(u64::MAX)
    }
}

#[derive(Default)]
struct Shared {
    stop: AtomicBool,
    engine_pid: AtomicU32,
    restarts: AtomicU64,
    io_threads: Arc<AtomicUsize>,
}

#[derive(Clone)]
pub struct IoThreads {
    live: Arc<AtomicUsize>,
}

impl IoThreads {
    pub fn live(&self) -> usize {
        self.live.load(Ordering::Acquire)
    }
}

struct LiveThread {
    live: Arc<AtomicUsize>,
}

impl LiveThread {
    fn enter(live: &Arc<AtomicUsize>) -> Self {
        live.fetch_add(1, Ordering::AcqRel);
        Self {
            live: Arc::clone(live),
        }
    }
}

impl Drop for LiveThread {
    fn drop(&mut self) {
        self.live.fetch_sub(1, Ordering::AcqRel);
    }
}

pub struct EngineHost {
    shared: Arc<Shared>,
    driver: Option<JoinHandle<Teardown>>,
}

impl EngineHost {
    pub fn start(
        launch: EngineLaunch,
        config: HostConfig,
    ) -> io::Result<(EngineHost, EngineClient)> {
        Self::launch(launch, config, false)
    }

    fn launch(
        launch: EngineLaunch,
        config: HostConfig,
        stateless: bool,
    ) -> io::Result<(EngineHost, EngineClient)> {
        let (mut client, side) =
            connect(config.command_capacity.max(1), config.event_capacity.max(1));
        let mut driver = Driver::new(launch, config, side);
        if stateless {
            driver.requests = Some(client.enable_swaps());
        }
        let host = Self::supervise(driver)?;
        if let Some(driver) = host.driver.as_ref() {
            client.wake_with(driver.thread().clone());
        }
        Ok((host, client))
    }

    fn supervise(driver: Driver) -> io::Result<EngineHost> {
        let shared = Arc::clone(&driver.shared);
        let telemetry = Carried::here();
        let driver = thread::Builder::new()
            .name("ardia-engine-supervisor".into())
            .spawn(move || telemetry.run(|| driver.run()))?;
        Ok(EngineHost {
            shared,
            driver: Some(driver),
        })
    }

    pub fn engine_pid(&self) -> Option<u32> {
        Some(self.shared.engine_pid.load(Ordering::Acquire)).filter(|&pid| pid != 0)
    }

    pub fn io_threads(&self) -> IoThreads {
        IoThreads {
            live: Arc::clone(&self.shared.io_threads),
        }
    }

    pub fn total_restarts(&self) -> u64 {
        self.shared.restarts.load(Ordering::Acquire)
    }

    pub fn shutdown(mut self) -> Teardown {
        self.stop_and_join()
    }

    pub fn shutdown_when_released(hosts: Receiver<Self>) -> Teardown {
        hosts
            .into_iter()
            .last()
            .map(Self::shutdown)
            .unwrap_or_default()
    }

    fn stop_and_join(&mut self) -> Teardown {
        self.shared.stop.store(true, Ordering::Release);
        if let Some(driver) = self.driver.as_ref() {
            driver.thread().unpark();
        }
        let Some(driver) = self.driver.take() else {
            return Teardown::default();
        };
        driver.join().unwrap_or_else(|_| {
            log::error!("engine ipc: the supervisor thread panicked");
            Teardown::new(Some(TeardownError::SupervisorPanicked), None)
        })
    }
}

impl Drop for EngineHost {
    fn drop(&mut self) {
        self.stop_and_join();
    }
}

struct Generation {
    epoch: EngineEpoch,
    process: EngineProcess,
    outbox: SyncSender<Vec<u8>>,
    last_frame_ms: Arc<AtomicU64>,
    seen_frame_ms: u64,
    dropped: Arc<AtomicU64>,
    cancelled: Arc<AtomicBool>,
    delivery: SyncSender<Stamped<EngineEvent>>,
    reader: Option<JoinHandle<()>>,
}

fn read_the_last_words(reader: Option<&JoinHandle<()>>) {
    let deadline = Instant::now() + LAST_WORDS;
    while reader.is_some_and(|it| !it.is_finished()) && Instant::now() < deadline {
        thread::park_timeout(DELIVERY_RETRY);
    }
}

struct Driver {
    launch: EngineLaunch,
    config: HostConfig,
    clock: Clock,
    supervisor: Supervisor,
    commands: Receiver<OutboundCommand>,
    events: SyncSender<Stamped<EngineEvent>>,
    published_epoch: Arc<AtomicU64>,
    refused: Arc<AtomicU64>,
    ledger: Arc<Mutex<Ledger>>,
    shared: Arc<Shared>,
    generation: Option<Generation>,
    requests: Option<Receiver<Request>>,
    handover: Option<Handover>,
    stalled: Option<Vec<u8>>,
    heartbeat_nonce: u64,
    shutdown_requested: bool,
    last_loss: Option<LossReason>,
    lifecycle: SyncSender<Stamped<EngineEvent>>,
    pending_lifecycle: VecDeque<Stamped<EngineEvent>>,
    kill_tree: KillTree,
    old_tree: Teardown,
}

impl Driver {
    fn new(launch: EngineLaunch, config: HostConfig, side: HostSide) -> Self {
        Self {
            launch,
            config,
            clock: Clock {
                origin: Instant::now(),
            },
            supervisor: Supervisor::new(config.supervisor),
            commands: side.commands,
            events: side.events,
            published_epoch: side.published_epoch,
            refused: side.refused,
            ledger: Arc::default(),
            shared: Arc::default(),
            generation: None,
            requests: None,
            handover: None,
            stalled: None,
            heartbeat_nonce: 0,
            shutdown_requested: false,
            last_loss: None,
            lifecycle: side.lifecycle,
            pending_lifecycle: VecDeque::new(),
            kill_tree: Box::new(EngineProcess::kill_tree_within),
            old_tree: Teardown::default(),
        }
    }

    fn run(mut self) -> Teardown {
        self.feed(SupervisorInput::Start);
        while !self.supervisor.state().is_terminal() {
            if self.stop_is_due() {
                self.shutdown_requested = true;
                self.discard_other();
                self.feed(SupervisorInput::Shutdown);
                continue;
            }
            self.pump_commands();
            thread::park_timeout(self.rest_for());
            self.observe_generation();
            if !self.shutdown_requested && self.requests.is_some() {
                self.drive_swap();
            }
            self.feed(SupervisorInput::Tick);
            self.flush_lifecycle();
        }
        self.discard_other();
        if let Some(generation) = self.generation.take() {
            self.teardown(generation, false);
        }
        self.shared.engine_pid.store(0, Ordering::Release);
        self.old_tree.attempt(&mut self.kill_tree, Duration::ZERO);
        self.old_tree
    }

    fn stop_is_due(&self) -> bool {
        !self.shutdown_requested && self.shared.stop.load(Ordering::Acquire)
    }

    fn rest_for(&self) -> Duration {
        if self.stop_is_due() {
            return Duration::ZERO;
        }
        let rest = Duration::from_millis(self.supervisor.rest_ms(self.clock.now_ms()));
        if self.stalled.is_some() || self.handover.is_some() {
            rest.min(self.config.poll_interval)
        } else {
            rest
        }
    }

    fn old_tree_is_gone(&mut self) -> io::Result<()> {
        self.old_tree.attempt(&mut self.kill_tree, Duration::ZERO);
        self.old_tree.outcome().map_err(io::Error::other)
    }

    fn pump_commands(&mut self) {
        if let Some(bytes) = self.stalled.take() {
            self.forward(bytes);
        }
        while self.stalled.is_none() && self.engine_takes_commands() {
            match self.commands.try_recv() {
                Ok(outbound) => self.forward_command(outbound),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    self.shared.stop.store(true, Ordering::Release);
                    break;
                }
            }
        }
    }

    fn engine_takes_commands(&self) -> bool {
        self.generation.is_some()
            && matches!(
                self.supervisor.state(),
                SupervisorState::Starting { .. } | SupervisorState::Running { .. }
            )
    }

    fn forward_command(&mut self, outbound: OutboundCommand) {
        let running = self.generation.as_ref().map(|it| it.epoch);
        if running != Some(outbound.epoch) {
            locked(&self.ledger).refused(&outbound.command);
            self.refused.fetch_add(1, Ordering::AcqRel);
            return;
        }
        {
            let mut ledger = locked(&self.ledger);
            ledger.sent(&outbound.command);
            if self.requests.is_some() {
                ledger.record_for_replay(outbound.seq.0, &outbound.command);
            }
        }
        match (ShellMessage::Command {
            seq: outbound.seq.0,
            command: outbound.command,
        })
        .to_frame()
        {
            Ok(bytes) => self.forward(bytes),
            Err(error) => log::warn!("engine ipc: dropping command {}: {error}", outbound.seq.0),
        }
    }

    fn forward(&mut self, bytes: Vec<u8>) {
        let Some(generation) = self.generation.as_ref() else {
            return;
        };
        match generation.outbox.try_send(bytes) {
            Ok(()) | Err(TrySendError::Disconnected(_)) => {}
            Err(TrySendError::Full(bytes)) => self.stalled = Some(bytes),
        }
    }

    fn observe_generation(&mut self) {
        let Some(generation) = self.generation.as_mut() else {
            return;
        };
        let epoch = generation.epoch;
        let last_frame_ms = generation.last_frame_ms.load(Ordering::Acquire);
        let alive = last_frame_ms > generation.seen_frame_ms;
        generation.seen_frame_ms = last_frame_ms;
        let dropped = generation.dropped.swap(0, Ordering::AcqRel);
        let exited = generation.process.has_exited();
        if dropped > 0 {
            self.report_overflow(epoch, dropped);
        }
        if alive {
            let alive_at_ms = self
                .supervisor
                .alive_at_ms(self.clock.now_ms(), last_frame_ms);
            self.feed_at(alive_at_ms, SupervisorInput::Alive { epoch });
        }
        if exited {
            self.feed(SupervisorInput::Exited { epoch });
        }
    }

    fn report_overflow(&mut self, epoch: EngineEpoch, dropped: u64) {
        match self.pending_lifecycle.back_mut() {
            Some(Stamped {
                epoch: waiting,
                value: EngineEvent::Overflowed { dropped: total },
            }) if *waiting == epoch => *total = total.saturating_add(dropped),
            _ => self.emit(epoch, EngineEvent::Overflowed { dropped }),
        }
    }

    fn feed(&mut self, input: SupervisorInput) {
        self.feed_at(self.clock.now_ms(), input);
    }

    fn feed_at(&mut self, now_ms: u64, input: SupervisorInput) {
        let action = self.supervisor.step(now_ms, input);
        self.shared
            .restarts
            .store(self.supervisor.total_restarts(), Ordering::Release);
        self.apply(action);
    }

    fn apply(&mut self, action: SupervisorAction) {
        match action {
            SupervisorAction::None => {}
            SupervisorAction::Spawn { epoch } => self.spawn(epoch),
            SupervisorAction::SendHeartbeat { epoch } => {
                self.heartbeat_nonce = self.heartbeat_nonce.wrapping_add(1);
                self.send_control(
                    epoch,
                    &ShellMessage::Heartbeat {
                        nonce: self.heartbeat_nonce,
                    },
                );
            }
            SupervisorAction::RequestShutdown { epoch } => {
                self.send_control(epoch, &ShellMessage::Shutdown)
            }
            SupervisorAction::Kill { epoch, reason } => {
                if self.handover.is_some() && self.replace_lost(epoch, reason) {
                    return;
                }
                let ended = self
                    .generation
                    .take_if(|generation| generation.epoch == epoch);
                health::count_loss(reason, ended.is_some(), self.supervisor.state());
                if let Some(generation) = ended {
                    self.teardown(generation, loss_reason(reason).is_some());
                }
                self.stalled = None;
                if let Some(reason) = loss_reason(reason) {
                    self.last_loss = Some(reason);
                    self.emit(epoch, EngineEvent::Lost { reason });
                }
            }
        }
    }

    fn send_control(&mut self, epoch: EngineEpoch, message: &ShellMessage) {
        let Some(generation) = self
            .generation
            .as_ref()
            .filter(|generation| generation.epoch == epoch)
        else {
            return;
        };
        if let Ok(bytes) = message.to_frame() {
            let _ignored_when_full = generation.outbox.try_send(bytes);
        }
    }

    fn spawn(&mut self, epoch: EngineEpoch) {
        self.published_epoch.store(epoch.get(), Ordering::Release);
        self.stalled = None;
        let ready = self.old_tree_is_gone();
        match ready.and_then(|()| EngineProcess::spawn(&self.launch, epoch)) {
            Ok((process, channel)) => {
                self.shared
                    .engine_pid
                    .store(process.id(), Ordering::Release);
                let replacing = self.last_loss.take();
                let pages = locked(&self.ledger).hand_over_to(epoch);
                self.emit(epoch, EngineEvent::Started { replacing, pages });
                let (generation, pending) =
                    self.wire(epoch, process, channel, Arc::clone(&self.ledger));
                self.deliver(&generation, pending);
                self.generation = Some(generation);
            }
            Err(error) => {
                log::error!(
                    "engine ipc: spawning engine epoch {} failed: {error}",
                    epoch.get()
                );
                self.feed(SupervisorInput::Exited { epoch });
                self.last_loss = Some(LossReason::SpawnFailed);
            }
        }
    }

    fn wire(
        &self,
        epoch: EngineEpoch,
        process: EngineProcess,
        channel: EngineChannel,
        ledger: Arc<Mutex<Ledger>>,
    ) -> (Generation, Receiver<Stamped<EngineEvent>>) {
        let (outbox, inbox) = sync_channel::<Vec<u8>>(self.config.writer_capacity.max(1));
        let last_frame_ms = Arc::new(AtomicU64::new(0));
        let EngineChannel { reader, writer } = channel;
        let writer_name = format!("ardia-engine-writer-{}", epoch.get());
        if let Err(error) = thread::Builder::new().name(writer_name).spawn({
            let live = LiveThread::enter(&self.shared.io_threads);
            move || {
                let _live = live;
                write_loop(inbox, writer);
            }
        }) {
            log::error!(
                "engine ipc: starting the writer for epoch {} failed: {error}",
                epoch.get()
            );
        }
        let dropped = Arc::new(AtomicU64::new(0));
        let cancelled = Arc::new(AtomicBool::new(false));
        let (backlog, pending) =
            sync_channel::<Stamped<EngineEvent>>(self.config.backlog_capacity.max(1));
        let delivery = backlog.clone();
        let intake = Intake {
            epoch,
            backlog,
            last_frame_ms: Arc::clone(&last_frame_ms),
            dropped: Arc::clone(&dropped),
            clock: self.clock,
            ledger,
            resync_owed: false,
            delivering: true,
            supervisor: thread::current(),
        };
        let reader_name = format!("ardia-engine-reader-{}", epoch.get());
        let reader = thread::Builder::new().name(reader_name).spawn({
            let live = LiveThread::enter(&self.shared.io_threads);
            move || {
                let _live = live;
                read_loop(reader, intake);
            }
        });
        if let Err(error) = &reader {
            log::error!(
                "engine ipc: starting the reader for epoch {} failed: {error}",
                epoch.get()
            );
        }
        let generation = Generation {
            epoch,
            process,
            outbox,
            last_frame_ms,
            seen_frame_ms: 0,
            dropped,
            cancelled,
            delivery,
            reader: reader.ok(),
        };
        (generation, pending)
    }

    fn deliver(&self, generation: &Generation, pending: Receiver<Stamped<EngineEvent>>) {
        let epoch = generation.epoch;
        let events = self.events.clone();
        let stop = Arc::clone(&generation.cancelled);
        let delivery_name = format!("ardia-engine-delivery-{}", epoch.get());
        if let Err(error) = thread::Builder::new().name(delivery_name).spawn({
            let live = LiveThread::enter(&self.shared.io_threads);
            move || {
                let _live = live;
                deliver_loop(pending, events, stop);
            }
        }) {
            log::error!(
                "engine ipc: starting the delivery for epoch {} failed: {error}",
                epoch.get()
            );
        }
    }

    fn teardown(&mut self, generation: Generation, lost: bool) {
        generation.cancelled.store(true, Ordering::Release);
        let _woken_already_when_full = generation.delivery.try_send(Stamped {
            epoch: generation.epoch,
            value: EngineEvent::Ready,
        });
        let before = self.clock.now_ms();
        let tree = Teardown::of(generation.process, &mut self.kill_tree);
        if self.generation.is_some() {
            self.supervisor
                .exclude_teardown(self.clock.now_ms().saturating_sub(before));
        }
        if let Err(error) = tree.outcome() {
            note_engine_process(EngineProcessEvent::TeardownFailed);
            log::warn!(
                "engine ipc: tearing down engine epoch {} failed: {error}",
                generation.epoch.get()
            );
        }
        self.old_tree.include(tree);
        if self.generation.is_none() {
            self.shared.engine_pid.store(0, Ordering::Release);
        }
        if lost {
            read_the_last_words(generation.reader.as_ref());
        }
    }

    fn emit(&mut self, epoch: EngineEpoch, value: EngineEvent) {
        if self.pending_lifecycle.len() >= MAX_PENDING_LIFECYCLE {
            self.pending_lifecycle.pop_front();
            log::warn!(
                "engine ipc: the UI has not polled through {MAX_PENDING_LIFECYCLE} engine lifecycle changes; the oldest was dropped"
            );
        }
        self.pending_lifecycle.push_back(Stamped { epoch, value });
        self.flush_lifecycle();
    }

    fn flush_lifecycle(&mut self) {
        while let Some(next) = self.pending_lifecycle.pop_front() {
            match self.lifecycle.try_send(next) {
                Ok(()) => {}
                Err(TrySendError::Full(next)) => {
                    self.pending_lifecycle.push_front(next);
                    return;
                }
                Err(TrySendError::Disconnected(_)) => {
                    self.pending_lifecycle.clear();
                    return;
                }
            }
        }
    }
}

fn loss_reason(reason: KillReason) -> Option<LossReason> {
    match reason {
        KillReason::Exited => Some(LossReason::Crashed),
        KillReason::Hung => Some(LossReason::Hung),
        KillReason::StartupTimeout => Some(LossReason::StartupTimeout),
        KillReason::Shutdown | KillReason::ShutdownTimeout => None,
    }
}
