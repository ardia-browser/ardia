use state::history_index::{FullTextHit, IndexStats, IndexStatus};

use super::MockUiHost;
use crate::host::IndexReply;

pub(super) type Found = IndexReply<Vec<FullTextHit>>;

#[derive(Clone, Default)]
pub struct PageTextMock {
    pub hits: Vec<FullTextHit>,
    pub stats: IndexStats,
    pub problem: Option<IndexStatus>,
    pub asked: Vec<String>,
    pub deleted: Vec<Option<i64>>,
    pub delete_fails: bool,
    pub retries: usize,
}

impl PageTextMock {
    pub(super) fn answer<T>(&self, value: T) -> IndexReply<T> {
        let (answer, reply) = futures::channel::oneshot::channel();
        let _ = answer.send(self.problem.map_or(Ok(value), Err));
        reply
    }

    pub(super) fn retry(&mut self) -> IndexReply<IndexStats> {
        self.retries += 1;
        self.answer(self.stats)
    }

    pub(super) fn search(&mut self, query: &str, limit: usize) -> IndexReply<Vec<FullTextHit>> {
        self.asked.push(query.to_owned());
        self.answer(self.hits.iter().take(limit).cloned().collect())
    }

    pub(super) fn delete(&mut self, since_ms: Option<i64>) -> IndexReply<usize> {
        self.deleted.push(since_ms);
        if self.delete_fails {
            let (answer, reply) = futures::channel::oneshot::channel();
            let _ = answer.send(Err(IndexStatus::Unavailable));
            return reply;
        }
        self.stats = IndexStats::default();
        self.answer(0)
    }
}

impl MockUiHost {
    pub fn page_text<R>(&self, change: impl FnOnce(&mut PageTextMock) -> R) -> R {
        change(&mut self.recorded.lock().page_text)
    }

    pub fn store_page_text(&self, change: impl FnOnce(&mut PageTextMock)) {
        self.page_text(change);
        self.signal
            .emit(crate::host_data::HostTopics::PAGE_TEXT_STORED);
    }

    pub fn change_page_text(&self, change: impl FnOnce(&mut PageTextMock)) {
        self.page_text(change);
        self.signal.emit(crate::host_data::HostTopics::PAGE_TEXT);
    }
}
