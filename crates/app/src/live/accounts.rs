use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use state::live::{LiveAccount, LiveFolder, LiveSourceId, LiveState};

use super::{LiveHub, source_slot};

impl LiveHub {
    pub(super) fn disconnect(&self, source: LiveSourceId) {
        let disconnect_seq = if source == LiveSourceId::Github {
            self.begin_github_connect()
        } else {
            self.begin_account_write(source)
        };
        let async_disconnect = self.main.lock().is_some();
        if async_disconnect && let Some(live) = self.me.upgrade() {
            let token = crate::counted::token();
            if let Err(problem) =
                crate::counted::thread_under("live-disconnect", token, move || {
                    live.disconnect_at(source, disconnect_seq);
                })
            {
                log::warn!(
                    "couldn't disconnect {} in the background: {problem}",
                    source.key()
                );
            }
        } else {
            self.disconnect_at(source, disconnect_seq);
        }
    }

    fn disconnect_at(&self, source: LiveSourceId, disconnect_seq: u64) -> bool {
        if source == LiveSourceId::Github {
            self.disconnect_github_at(disconnect_seq)
        } else {
            self.disconnect_account_at(source, disconnect_seq)
        }
    }

    pub(crate) fn begin_account_write(&self, source: LiveSourceId) -> u64 {
        self.account_seqs[source_slot(source)].fetch_add(1, Ordering::AcqRel) + 1
    }

    pub(super) fn disconnect_account_at(&self, source: LiveSourceId, disconnect_seq: u64) -> bool {
        let _writing = self.account_writes.lock();
        if self.account_seqs[source_slot(source)].load(Ordering::Acquire) != disconnect_seq {
            return false;
        }
        if !self.secrets.delete(&self.endpoints.account(source)) {
            return false;
        }
        self.update_if(
            true,
            |s| s.accounts.contains_key(&source),
            |s| s.set_account(source, None),
        );
        true
    }

    pub(crate) fn store_account_secret(&self, source: LiveSourceId, secret: &str) -> bool {
        let _writing = self.account_writes.lock();
        self.begin_account_write(source);
        self.secrets.set(&self.endpoints.account(source), secret)
    }

    pub(super) fn disconnect_github_at(&self, disconnect_seq: u64) -> bool {
        let disconnected = {
            let mut auth = self.github_auth.lock();
            if auth.last_connect_seq() > disconnect_seq {
                return false;
            }
            if self
                .secrets
                .delete(&self.endpoints.account(LiveSourceId::Github))
            {
                let next_gen = auth.bump_generation();
                self.github_paused_until.store(0, Ordering::Release);
                self.set_account_state(LiveSourceId::Github, None, Some(next_gen));
                true
            } else {
                false
            }
        };
        if disconnected {
            self.changed(true);
        }
        disconnected
    }

    pub(super) fn set_account_state(
        &self,
        source: LiveSourceId,
        account: Option<LiveAccount>,
        next_github_gen: Option<u64>,
    ) {
        let _ui = (source == LiveSourceId::Github).then(|| self.github_ui.lock());
        let mut guard = self.state.lock();
        let state = Arc::make_mut(&mut guard);
        if source == LiveSourceId::Github {
            self.github_marks
                .account_changes(state.accounts.get(&source), account.as_ref());
        }
        state.set_account(source, account);
        self.bump_source_gen(source);
        self.next_auto_at.lock().retain(|id, _| {
            state
                .folders
                .get(id)
                .is_some_and(|f| !f.sources.contains(&source))
        });
        if source == LiveSourceId::Github {
            if let Some(next_gen) = next_github_gen {
                self.github_generation.store(next_gen, Ordering::Release);
            }
            let pending: Vec<(String, Vec<String>)> = state
                .completing
                .iter()
                .map(|(folder, ids)| {
                    (
                        folder.clone(),
                        ids.iter()
                            .filter(|id| id.starts_with("github:"))
                            .cloned()
                            .collect::<Vec<_>>(),
                    )
                })
                .filter(|(_, ids)| !ids.is_empty())
                .collect();
            for (folder, ids) in pending {
                state.finish_completing(&folder, &ids);
            }
        }
        drop(guard);
        self.forget_another_accounts_marks();
    }

    pub(crate) fn mark_accounts_changed(&self, source: LiveSourceId) {
        let guard = self.state.lock();
        self.bump_source_gen(source);
        self.next_auto_at.lock().retain(|id, _| {
            guard
                .folders
                .get(id)
                .is_some_and(|f| !f.sources.contains(&source))
        });
    }

    pub(super) fn sync_auto_schedule(
        &self,
        before_accounts: &BTreeMap<LiveSourceId, LiveAccount>,
        before_folders: &BTreeMap<String, LiveFolder>,
        state: &LiveState,
    ) {
        if state.accounts != *before_accounts {
            for src in [
                LiveSourceId::Github,
                LiveSourceId::Bitbucket,
                LiveSourceId::Notion,
                LiveSourceId::Confluence,
                LiveSourceId::Gdrive,
            ] {
                if state.accounts.get(&src) != before_accounts.get(&src) {
                    self.bump_source_gen(src);
                }
            }
            self.next_auto_at.lock().retain(|id, _| {
                state.folders.get(id).is_some_and(|f| {
                    f.sources
                        .iter()
                        .all(|src| state.accounts.get(src) == before_accounts.get(src))
                })
            });
        } else if state.folders != *before_folders {
            let mut next_auto = self.next_auto_at.lock();
            next_auto.retain(|id, _| {
                state
                    .folders
                    .get(id)
                    .is_some_and(|f| before_folders.get(id) == Some(f))
            });
        }
    }
}
