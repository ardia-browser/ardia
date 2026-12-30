use parking_lot::Mutex;

#[derive(Default)]
pub(super) struct SlotSignal {
    state: Mutex<(u64, Vec<std::task::Waker>)>,
}

impl SlotSignal {
    pub(super) fn generation(&self) -> u64 {
        self.state.lock().0
    }

    pub(super) fn notify(&self) {
        let mut state = self.state.lock();
        state.0 = state.0.wrapping_add(1);
        for waker in state.1.drain(..) {
            waker.wake();
        }
    }

    async fn changed_since(&self, seen: u64) {
        std::future::poll_fn(|cx| {
            let mut state = self.state.lock();
            if state.0 != seen {
                std::task::Poll::Ready(())
            } else {
                if !state.1.iter().any(|w| w.will_wake(cx.waker())) {
                    state.1.push(cx.waker().clone());
                }
                std::task::Poll::Pending
            }
        })
        .await;
    }

    pub(super) async fn wait_until(&self, mut seen: u64, ready: impl Fn() -> bool) {
        loop {
            self.changed_since(seen).await;
            seen = self.generation();
            if ready() {
                return;
            }
        }
    }
}
