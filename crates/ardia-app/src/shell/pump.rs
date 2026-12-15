use futures::Stream as _;
use futures::channel::mpsc::UnboundedReceiver;

use super::Shell;

pub(super) const PUMP_TURN: std::time::Duration = std::time::Duration::from_millis(1);

impl Shell {
    pub(super) async fn next_pump(
        &mut self,
        cx: &gpui::AsyncApp,
        wakes: &mut UnboundedReceiver<()>,
        opened: bool,
    ) -> bool {
        let mut yielded = false;
        if !opened {
            #[cfg(target_os = "macos")]
            let wait = self.wait_for_pump(wakes, |shell| cx.update(|cx| shell.sync_menu(cx)));
            #[cfg(not(target_os = "macos"))]
            let wait = async { futures::StreamExt::next(wakes).await.is_some() };
            let mut wait = std::pin::pin!(wait);
            let awake = std::future::poll_fn(|task| {
                let result = wait.as_mut().poll(task);
                yielded |= result.is_pending();
                result
            })
            .await;
            if !awake {
                return false;
            }
        }
        if !yielded {
            let turn = cx.background_executor().timer(PUMP_TURN);
            cx.foreground_executor().spawn(turn).await;
        }
        for _ in 0..wakes.size_hint().0 {
            if wakes.try_recv().is_err() {
                break;
            }
        }
        true
    }
}
