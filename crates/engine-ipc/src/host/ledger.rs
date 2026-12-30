use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

use crate::client::swap::Request;
use crate::epoch::EngineEpoch;
use crate::message::{Command, EngineEvent, EngineMessage, TabPage};

#[derive(Clone, Debug, Default)]
pub(super) struct Ledger {
    epoch: EngineEpoch,
    acked: u64,
    sizes: BTreeMap<u64, Command>,
    navigated: BTreeMap<u64, u64>,
    tabs: BTreeMap<u64, Option<TabPage>>,
}

pub(super) fn locked(ledger: &Mutex<Ledger>) -> MutexGuard<'_, Ledger> {
    ledger.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Ledger {
    pub(super) fn hand_over_to(&mut self, epoch: EngineEpoch) -> Vec<TabPage> {
        self.epoch = epoch;
        self.acked = 0;
        self.pages()
    }

    pub(super) fn prepare_standby(&mut self, epoch: EngineEpoch) {
        self.epoch = epoch;
    }

    pub(super) fn record_for_replay(&mut self, seq: u64, command: &Command) {
        match command {
            Command::Navigate { tab, .. } => {
                self.navigated.insert(*tab, seq);
            }
            Command::Resize { tab, .. } => {
                self.sizes.insert(*tab, command.clone());
            }
            Command::Close { .. } => {}
        }
    }

    pub(super) fn replay(&self, request: &Request) -> Option<Vec<Command>> {
        if request.epoch != self.epoch
            || self.acked != request.last_command
            || self.tabs.len() != request.visible.iter().count()
        {
            return None;
        }
        let mut commands = Vec::new();
        for (&tab, page) in &self.tabs {
            let page = page.as_ref()?;
            if !request.visible.contains(tab) || page.acked < *self.navigated.get(&tab)? {
                return None;
            }
            commands.push(Command::Navigate {
                tab,
                url: page.url.to_string(),
            });
            commands.push(self.sizes.get(&tab)?.clone());
        }
        Some(commands)
    }

    pub(super) fn sent(&mut self, command: &Command) {
        match command {
            Command::Navigate { tab, .. } | Command::Resize { tab, .. } => {
                self.tabs.entry(*tab).or_default();
            }
            Command::Close { .. } => {
                self.refused(command);
            }
        }
    }

    pub(super) fn refused(&mut self, command: &Command) {
        if let Command::Close { tab } = command {
            self.tabs.remove(tab);
            self.sizes.remove(tab);
            self.navigated.remove(tab);
        }
    }

    pub(super) fn received(&mut self, epoch: EngineEpoch, message: &EngineMessage) {
        if epoch != self.epoch {
            return;
        }
        match message {
            EngineMessage::CommandAck { seq } => self.acked = self.acked.max(*seq),
            EngineMessage::NavigationCommitted { tab, url } => {
                if let Some(page) = self.tabs.get_mut(tab) {
                    *page = Some(TabPage {
                        tab: *tab,
                        url: url.as_str().into(),
                        acked: self.acked,
                    });
                }
            }
            EngineMessage::Ready
            | EngineMessage::HeartbeatAck { .. }
            | EngineMessage::Surface { .. } => {}
        }
    }

    pub(super) fn resync(&self) -> EngineEvent {
        EngineEvent::Resynced {
            acked: self.acked,
            pages: self.pages(),
        }
    }

    pub(super) fn pages(&self) -> Vec<TabPage> {
        self.tabs.values().flatten().cloned().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TAB: u64 = 7;

    #[derive(Clone, Copy, Debug)]
    enum Step {
        Navigate,
        Close,
        RefuseNavigate,
        RefuseClose,
        Ack,
        Commit { epoch: u64 },
        Replace,
    }

    #[test]
    fn every_five_step_sequence_hands_over_only_the_last_page_of_an_open_tab() {
        let steps = [
            Step::Navigate,
            Step::Close,
            Step::RefuseNavigate,
            Step::RefuseClose,
            Step::Ack,
            Step::Commit { epoch: 1 },
            Step::Commit { epoch: 2 },
            Step::Replace,
        ];
        for walk in 0..steps.len().pow(5) {
            let mut ledger = Ledger::default();
            assert_eq!(ledger.hand_over_to(EngineEpoch(1)), Vec::new());
            let (mut open, mut page, mut epoch, mut acked) = (false, None, 1, 0);
            let mut taken = Vec::new();
            let mut rest = walk;
            for at in 1..=5 {
                let step = steps[rest % steps.len()];
                rest /= steps.len();
                taken.push(step);
                let navigate = Command::Navigate {
                    tab: TAB,
                    url: "https://ardia.dev/asked".into(),
                };
                match step {
                    Step::Navigate => {
                        ledger.sent(&navigate);
                        open = true;
                    }
                    Step::RefuseNavigate => ledger.refused(&navigate),
                    Step::Close | Step::RefuseClose => {
                        let close = Command::Close { tab: TAB };
                        if matches!(step, Step::Close) {
                            ledger.sent(&close);
                        } else {
                            ledger.refused(&close);
                        }
                        (open, page) = (false, None);
                    }
                    Step::Ack => {
                        ledger.received(EngineEpoch(epoch), &EngineMessage::CommandAck { seq: at });
                        acked = at;
                    }
                    Step::Commit { epoch: from } => {
                        let url = format!("https://ardia.dev/{at}");
                        ledger.received(
                            EngineEpoch(from),
                            &EngineMessage::NavigationCommitted {
                                tab: TAB,
                                url: url.clone(),
                            },
                        );
                        if open && from == epoch {
                            page = Some(TabPage {
                                tab: TAB,
                                url: url.into(),
                                acked,
                            });
                        }
                    }
                    Step::Replace => {
                        epoch += 1;
                        acked = 0;
                        let handed = ledger.hand_over_to(EngineEpoch(epoch));
                        assert_eq!(handed, Vec::from_iter(page.clone()), "{taken:?}");
                    }
                }
                let pages = Vec::from_iter(page.clone());
                assert_eq!(
                    ledger.resync(),
                    EngineEvent::Resynced { acked, pages },
                    "{taken:?}"
                );
            }
        }
    }
}
