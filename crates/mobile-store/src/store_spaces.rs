use std::sync::atomic::Ordering;

use crate::{Delta, Store, StoreEvent, StoreResult, check_id, history, rows, settings};

const DELETED_SPACE_PREFIX: &str = "space.deleted.";

impl Store {
    pub fn clear_deleted_space(
        &self,
        space: &str,
        record: &str,
        fallback: Option<&str>,
        unassigned_before: Option<i64>,
        now: i64,
    ) -> StoreResult<()> {
        check_id(space)?;
        let receipt = format!("{DELETED_SPACE_PREFIX}{space}");
        let revision = {
            let mut data = self.tabs.write();
            let mut next = data.clone();
            let mut delta = Delta::default();
            next.close_space(
                space,
                fallback,
                unassigned_before.is_some(),
                now,
                &mut delta,
            );
            let (space, record) = (space.to_owned(), record.to_owned());
            let cleared = self.db.writer().run_after_flush(move |tx| {
                if settings::read_meta(tx, &receipt)?.as_ref() == Some(&record) {
                    return Ok(None);
                }
                for tab in &delta.put {
                    rows::put_tab(tx, tab)?;
                }
                let gone = history::delete_space(tx, &space, unassigned_before)?;
                settings::write_meta(tx, &receipt, &record)?;
                Ok(Some((delta, gone)))
            })?;
            let Some((delta, gone)) = cleared else {
                return Ok(());
            };
            self.forget_fetched(&delta);
            self.gone_pages.lock().add(gone);
            *data = next;
            self.revision
                .fetch_add(1, Ordering::AcqRel)
                .saturating_add(1)
        };
        self.emit(StoreEvent::TabsChanged {
            revision,
            change: None,
        });
        self.emit(StoreEvent::HistoryChanged {
            change: history::HistoryChange::Reset,
        });
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    use crate::history::{Transition, VisitInput};
    use crate::{OpenRequest, Store, StoreError, TabAction, TabOrigin};

    #[test]
    fn a_space_clear_cannot_overtake_a_retryable_write() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path(), true, Arc::new(|_| {})).unwrap();
        let blocked = Arc::new(AtomicBool::new(true));
        let busy = Arc::clone(&blocked);
        store
            .db
            .writer()
            .enqueue(move |_| {
                if busy.load(Ordering::Acquire) {
                    return Err(StoreError::Busy);
                }
                Ok(())
            })
            .unwrap();
        let request = OpenRequest {
            space_id: Some("work".to_owned()),
            ..OpenRequest::new("https://work.example/", TabOrigin::Typed)
        };
        store.apply(TabAction::Open { request }, 1).unwrap();
        store
            .record_visit_deferred(&VisitInput {
                url: "https://work.example/".to_owned(),
                title: String::new(),
                transition: Transition::Typed,
                space_id: Some("work".to_owned()),
                visited_ms: 2,
                is_private: false,
            })
            .unwrap()
            .unwrap();
        let before = store.snapshot();
        let clear = || store.clear_deleted_space("work", "first", Some("home"), None, 3);
        assert_eq!(clear(), Err(StoreError::Busy));
        assert_eq!(store.snapshot(), before);
        blocked.store(false, Ordering::Release);
        clear().unwrap();
        store.flush().unwrap();
        clear().unwrap();
        store.close().unwrap();
        let saved = Store::open(dir.path(), true, Arc::new(|_| {})).unwrap();
        assert_eq!(saved.snapshot().open, Vec::new());
        assert_eq!(saved.snapshot().archived_count, 1);
        assert_eq!(saved.history_page(None, "", 10).unwrap(), Vec::new());
    }
}
