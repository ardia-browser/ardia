use serde_json::{Map, Value};

use super::kinds::held_bucket_ms;

pub const GATE_EVENT: &str = "app_gate_stuck";
pub const STUCK_AFTER_NS: u64 = 2_000_000_000;
pub const TRACKED: usize = 32;
const SESSION_CAP: u8 = 12;
const COOLDOWN_NS: u64 = 60_000_000_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gate {
    OmniboxIndex,
    ContentRules,
    PageFirst,
    ProfileWaits,
    SwitchHold,
}

pub const GATES: usize = 5;

impl Gate {
    pub const ALL: [Gate; GATES] = [
        Gate::OmniboxIndex,
        Gate::ContentRules,
        Gate::PageFirst,
        Gate::ProfileWaits,
        Gate::SwitchHold,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Gate::OmniboxIndex => "omnibox_pending_index",
            Gate::ContentRules => "content_rules_when_ready",
            Gate::PageFirst => "page_first",
            Gate::ProfileWaits => "profile_waits",
            Gate::SwitchHold => "switch_hold",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entry {
    slot: Option<u8>,
    serial: u32,
}

#[derive(Clone, Copy)]
struct Queue {
    entries: [Option<(u32, u64)>; TRACKED],
    untracked: u32,
    reported_serial: Option<u32>,
    last_report_ns: Option<u64>,
}

impl Queue {
    const EMPTY: Queue = Queue {
        entries: [None; TRACKED],
        untracked: 0,
        reported_serial: None,
        last_report_ns: None,
    };

    fn depth(&self) -> u32 {
        self.entries.iter().flatten().count() as u32 + self.untracked
    }

    fn oldest(&self) -> Option<(u32, u64)> {
        self.entries
            .iter()
            .flatten()
            .min_by_key(|(_, at)| *at)
            .copied()
    }
}

pub struct Gates {
    queues: [Queue; GATES],
    serial: u32,
    reported: u8,
}

impl Default for Gates {
    fn default() -> Self {
        Self::new()
    }
}

impl Gates {
    pub const fn new() -> Self {
        Self {
            queues: [Queue::EMPTY; GATES],
            serial: 0,
            reported: 0,
        }
    }

    pub fn depth(&self, gate: Gate) -> u32 {
        self.queues[gate as usize].depth()
    }

    pub fn enter(&mut self, gate: Gate, now_ns: u64) -> Entry {
        self.serial = self.serial.wrapping_add(1);
        let queue = &mut self.queues[gate as usize];
        match queue.entries.iter().position(Option::is_none) {
            Some(slot) => {
                queue.entries[slot] = Some((self.serial, now_ns));
                Entry {
                    slot: Some(slot as u8),
                    serial: self.serial,
                }
            }
            None => {
                queue.untracked = queue.untracked.saturating_add(1);
                Entry {
                    slot: None,
                    serial: self.serial,
                }
            }
        }
    }

    pub fn leave(&mut self, gate: Gate, entry: Entry) {
        let queue = &mut self.queues[gate as usize];
        match entry.slot {
            Some(slot) => {
                let held = &mut queue.entries[usize::from(slot)];
                if held.is_some_and(|(serial, _)| serial == entry.serial) {
                    *held = None;
                }
            }
            None => queue.untracked = queue.untracked.saturating_sub(1),
        }
    }

    pub fn next_due(&self) -> Option<u64> {
        self.queues
            .iter()
            .filter_map(|queue| {
                let (serial, at) = queue.oldest()?;
                (queue.reported_serial != Some(serial)).then(|| at.saturating_add(STUCK_AFTER_NS))
            })
            .min()
    }

    pub fn tick(&mut self, now_ns: u64, mut found: impl FnMut(Map<String, Value>)) {
        for gate in Gate::ALL {
            let queue = &mut self.queues[gate as usize];
            let Some((serial, at)) = queue.oldest() else {
                continue;
            };
            let held = now_ns.saturating_sub(at);
            if held < STUCK_AFTER_NS || queue.reported_serial == Some(serial) {
                continue;
            }
            queue.reported_serial = Some(serial);
            if self.reported >= SESSION_CAP
                || queue
                    .last_report_ns
                    .is_some_and(|last| now_ns.saturating_sub(last) < COOLDOWN_NS)
            {
                continue;
            }
            queue.last_report_ns = Some(now_ns);
            self.reported += 1;
            found(Map::from_iter([
                ("gate".into(), gate.name().into()),
                ("oldest_ms".into(), held_bucket_ms(held).into()),
                ("depth".into(), queue.depth().into()),
            ]));
        }
    }
}
