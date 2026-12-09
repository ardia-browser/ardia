use std::sync::Arc;

use parking_lot::Mutex;
use tokio::runtime::{Builder, Handle, Runtime};
use tokio::sync::oneshot;

use crate::cancel::CancelToken;
use crate::error::{CoreError, CoreResult};

const MOST_BLOCKING_THREADS: usize = 4;

pub(crate) struct Worker {
    runtime: Mutex<Option<Runtime>>,
}

impl Worker {
    pub(crate) fn new(threads: u8) -> CoreResult<Self> {
        let runtime = Builder::new_multi_thread()
            .worker_threads(usize::from(threads.clamp(1, 4)))
            .max_blocking_threads(MOST_BLOCKING_THREADS)
            .thread_name("ardia-core")
            .build()
            .map_err(|_| CoreError::internal("runtime.start"))?;
        Ok(Self {
            runtime: Mutex::new(Some(runtime)),
        })
    }

    fn handle(&self) -> CoreResult<Handle> {
        self.runtime
            .lock()
            .as_ref()
            .map(|runtime| runtime.handle().clone())
            .ok_or(CoreError::Closed)
    }

    pub(crate) async fn run<T, F>(&self, work: F) -> CoreResult<T>
    where
        T: Send + 'static,
        F: FnOnce() -> CoreResult<T> + Send + 'static,
    {
        let handle = self.handle()?;
        let (reply, answer) = oneshot::channel();
        handle.spawn_blocking(move || {
            let _ = reply.send(work());
        });
        answer
            .await
            .map_err(|_| CoreError::internal("worker.lost"))?
    }

    pub(crate) async fn run_cancellable<T, F>(
        &self,
        cancel: Option<Arc<CancelToken>>,
        work: F,
    ) -> CoreResult<T>
    where
        T: Send + 'static,
        F: FnOnce(&CancelToken) -> CoreResult<T> + Send + 'static,
    {
        let token = cancel.unwrap_or_default();
        if token.is_cancelled() {
            return Err(CoreError::Cancelled);
        }
        let inside = Arc::clone(&token);
        let job = self.run(move || {
            if inside.is_cancelled() {
                return Err(CoreError::Cancelled);
            }
            work(&inside)
        });
        tokio::select! {
            biased;
            () = token.cancelled() => Err(CoreError::Cancelled),
            outcome = job => match outcome {
                Ok(_) if token.is_cancelled() => Err(CoreError::Cancelled),
                other => other,
            },
        }
    }

    pub(crate) fn shut_down(&self) {
        if let Some(runtime) = self.runtime.lock().take() {
            runtime.shutdown_background();
        }
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.shut_down();
    }
}
