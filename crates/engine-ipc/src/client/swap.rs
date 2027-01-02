use std::sync::Weak;
use std::sync::atomic::AtomicBool;

use super::*;
use crate::hotswap::TabSet;

pub(crate) struct SwapPort {
    sender: SyncSender<Request>,
    pending: Weak<AtomicBool>,
    requested: EngineEpoch,
    pub(super) issued: Arc<AtomicU64>,
}

pub(crate) struct Request {
    pub epoch: EngineEpoch,
    pub visible: TabSet,
    pub last_command: u64,
    pub open: Arc<AtomicBool>,
    pub issued: Arc<AtomicU64>,
}

impl EngineClient {
    pub(crate) fn enable_swaps(&mut self) -> Receiver<Request> {
        let (sender, receiver) = sync_channel(1);
        self.swaps = Some(SwapPort {
            sender,
            pending: Weak::new(),
            requested: EngineEpoch::NONE,
            issued: Arc::default(),
        });
        receiver
    }

    pub fn request_hot_swap(&mut self, visible: TabSet) -> bool {
        let Some(port) = &mut self.swaps else {
            return false;
        };
        if port.pending.upgrade().is_some()
            || self.announced == EngineEpoch::NONE
            || self.target != self.announced
        {
            return false;
        }
        let open = Arc::new(AtomicBool::new(true));
        port.pending = Arc::downgrade(&open);
        port.requested = self.target;
        let request = Request {
            epoch: self.target,
            visible,
            last_command: self.next_seq - 1,
            open,
            issued: Arc::clone(&port.issued),
        };
        if port.sender.try_send(request).is_err() {
            return false;
        }
        self.wake_host();
        true
    }

    pub fn cancel_hot_swap(&mut self) -> bool {
        let Some(port) = &mut self.swaps else {
            return true;
        };
        if self.target != port.requested {
            return true;
        }
        let Some(open) = port.pending.upgrade() else {
            return true;
        };
        if !open.swap(false, Ordering::AcqRel) {
            return false;
        }
        port.pending = Weak::new();
        true
    }
}
