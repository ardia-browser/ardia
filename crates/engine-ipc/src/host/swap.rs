use super::*;
use crate::hotswap::{HotSwap, HotSwapAction, HotSwapInput, HotSwapOutcome};
use crate::switches::chromium_whitespace;
use crate::{Command, EpochFence, SurfaceSlot};

impl EngineHost {
    pub fn start_stateless(
        launch: EngineLaunch,
        config: HostConfig,
    ) -> io::Result<(EngineHost, EngineClient)> {
        if launch.args.iter().any(|arg| {
            let arg = arg.to_string_lossy().to_ascii_lowercase();
            let name = arg
                .trim_start_matches(chromium_whitespace)
                .trim_start_matches(['-', '/']);
            name.starts_with("user-data-dir") || name.starts_with("ardia-out-of-process-engine")
        }) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Chromium requires exclusive profile ownership",
            ));
        }
        Self::launch(launch, config, true)
    }
}

pub(super) struct Handover {
    swap: HotSwap,
    other: Generation,
    standby: Option<Standby>,
}

struct Standby {
    request: Request,
    ledger: Arc<Mutex<Ledger>>,
    pending: Receiver<Stamped<EngineEvent>>,
    replay: Vec<Command>,
    surfaces: SurfaceSlot,
    committed: std::collections::BTreeSet<u64>,
    ready: bool,
}

impl Standby {
    fn send_replay(&self, generation: &Generation) -> bool {
        self.replay.iter().all(|command| {
            ShellMessage::Command {
                seq: self.request.last_command,
                command: command.clone(),
            }
            .to_frame()
            .is_ok_and(|bytes| generation.outbox.try_send(bytes).is_ok())
        })
    }

    fn matches_page(&self, tab: u64, url: &str) -> bool {
        self.replay.iter().any(|item| {
            matches!(item, Command::Navigate { tab: id, url: expected } if *id == tab && expected == url)
        })
    }

    fn input(&mut self, epoch: EngineEpoch) -> HotSwapInput {
        if !self.request.open.load(Ordering::Acquire) {
            return HotSwapInput::Cancel;
        }
        match self.pending.try_recv() {
            Err(TryRecvError::Disconnected) => HotSwapInput::Lost { epoch },
            Err(TryRecvError::Empty) => HotSwapInput::Tick,
            Ok(event) => match event.value {
                EngineEvent::Ready if !self.ready => {
                    self.ready = true;
                    HotSwapInput::Ready { epoch }
                }
                EngineEvent::CommandAck { seq }
                    if self.ready && seq == self.request.last_command =>
                {
                    HotSwapInput::Tick
                }
                EngineEvent::NavigationCommitted { tab, url }
                    if self.ready && self.matches_page(tab, &url) =>
                {
                    self.committed.insert(tab);
                    HotSwapInput::Tick
                }
                EngineEvent::Surface(frame)
                    if self.ready
                        && self.committed.contains(&frame.tab)
                        && frame.handle.size().0.min(frame.handle.size().1) > 0
                        && self.surfaces.offer(&mut EpochFence::new(epoch), frame) =>
                {
                    HotSwapInput::Surface(frame)
                }
                _ => HotSwapInput::Cancel,
            },
        }
    }
}

impl Driver {
    fn start_swap(&mut self, request: Request) -> Option<Handover> {
        if !request.open.load(Ordering::Acquire)
            || self.stalled.is_some()
            || self.old_tree_is_gone().is_err()
        {
            return None;
        }
        let mut snapshot = locked(&self.ledger).clone();
        let replay = snapshot.replay(&request)?;
        let (swap, epoch) = self
            .supervisor
            .begin_swap(self.clock.now_ms(), request.visible)?;
        request.issued.store(epoch.get(), Ordering::Release);
        snapshot.prepare_standby(epoch);
        let ledger = Arc::new(Mutex::new(snapshot));
        let (process, channel) = EngineProcess::spawn(&self.launch, epoch)
            .map_err(|error| {
                log::warn!("engine ipc: spawning standby failed: {error}");
            })
            .ok()?;
        let (other, pending) = self.wire(epoch, process, channel, Arc::clone(&ledger));
        Some(Handover {
            swap,
            other,
            standby: Some(Standby {
                request,
                ledger,
                pending,
                replay,
                surfaces: SurfaceSlot::default(),
                committed: Default::default(),
                ready: false,
            }),
        })
    }

    pub(super) fn discard_other(&mut self) {
        if let Some(handover) = self.handover.take() {
            self.teardown(handover.other, false);
        }
    }

    pub(super) fn drive_swap(&mut self) {
        let Some(mut handover) = self.handover.take() else {
            if let Some(request) = self
                .requests
                .as_ref()
                .and_then(|requests| requests.try_recv().ok())
            {
                self.handover = self.start_swap(request);
            }
            return;
        };
        let epoch = handover.other.epoch;
        let input = if handover.other.process.has_exited() {
            HotSwapInput::Lost { epoch }
        } else if let Some(standby) = &mut handover.standby {
            if handover.other.dropped.load(Ordering::Acquire) != 0 {
                HotSwapInput::Cancel
            } else {
                standby.input(epoch)
            }
        } else {
            HotSwapInput::Tick
        };
        match handover.swap.step(self.clock.now_ms(), input) {
            HotSwapAction::None => {}
            HotSwapAction::ReplayTabs(..)
                if handover
                    .standby
                    .as_ref()
                    .is_some_and(|next| next.send_replay(&handover.other)) => {}
            HotSwapAction::CutOverTo(_) => {
                self.promote(handover, None);
                return;
            }
            _ => {
                self.teardown(handover.other, false);
                return;
            }
        }
        self.handover = Some(handover);
    }

    pub(super) fn replace_lost(&mut self, epoch: EngineEpoch, reason: KillReason) -> bool {
        let Some(mut handover) = self.handover.take() else {
            return false;
        };
        if let HotSwapAction::KillAndFinish(_, HotSwapOutcome::Promoted { .. }) = handover
            .swap
            .step(self.clock.now_ms(), HotSwapInput::Lost { epoch })
        {
            if reason == KillReason::Exited {
                let active = self.generation.as_ref();
                read_the_last_words(active.and_then(|active| active.reader.as_ref()));
            }
            return self.promote(handover, Some(reason));
        }
        self.teardown(handover.other, false);
        false
    }

    fn promote(&mut self, mut handover: Handover, loss: Option<KillReason>) -> bool {
        let Some(standby) = handover.standby.take() else {
            return false;
        };
        let epoch = handover.other.epoch;
        let active = Arc::clone(&self.ledger);
        let current = locked(&active);
        if handover.other.process.has_exited()
            || handover.other.dropped.load(Ordering::Acquire) != 0
            || current.replay(&standby.request).as_ref() != Some(&standby.replay)
            || !standby.request.open.swap(false, Ordering::AcqRel)
        {
            drop(current);
            self.teardown(handover.other, false);
            return false;
        }
        let Some(generation) = self.generation.as_mut() else {
            self.teardown(handover.other, false);
            return false;
        };
        std::mem::swap(generation, &mut handover.other);
        self.supervisor.promote(self.clock.now_ms(), standby.ready);
        self.ledger = standby.ledger;
        self.shared
            .engine_pid
            .store(generation.process.id(), Ordering::Release);
        self.published_epoch.store(epoch.get(), Ordering::Release);
        drop(current);
        self.stalled = None;
        let pages = locked(&self.ledger).pages();
        self.emit(
            epoch,
            EngineEvent::Started {
                replacing: loss.and_then(loss_reason),
                pages,
            },
        );
        if standby.ready {
            self.emit(epoch, EngineEvent::Ready);
        }
        for tab in standby.request.visible.iter() {
            if let Some(frame) = standby.surfaces.latest(&EpochFence::new(epoch), tab) {
                self.emit(epoch, EngineEvent::Surface(frame));
            }
        }
        if let Some(generation) = &self.generation {
            self.deliver(generation, standby.pending);
        }
        if let Some(reason) = loss {
            health::count_loss(reason, true, self.supervisor.state());
            self.teardown(handover.other, false);
        } else {
            if let Ok(bytes) = ShellMessage::Shutdown.to_frame() {
                let _ = handover.other.outbox.try_send(bytes);
            }
            self.handover = Some(handover);
        }
        true
    }
}

#[cfg(test)]
mod tests;
