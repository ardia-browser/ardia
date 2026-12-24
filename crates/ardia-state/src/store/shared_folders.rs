use super::*;
use crate::ids::ProfileId;
use std::collections::HashSet;

pub(super) type SharedFolderKeys = Arc<HashSet<(ProfileId, String)>>;

pub(super) fn load_shared_folder_keys(dir: &DataDir) -> SharedFolderKeys {
    Arc::new(
        documents::load_shared_folders(dir)
            .into_iter()
            .map(|f| (ProfileId::new(f.profile_id.as_str()), f.group_key))
            .collect(),
    )
}

impl BrowserStore {
    pub fn set_shared_folders(&self, folders: HashSet<(ProfileId, String)>) {
        let folders = Arc::new(folders);
        let _commit = self.shared.committing.lock();
        *self.shared.shared_folders.lock() = Some(Arc::clone(&folders));
        let current = self.snapshot();
        if *current.shared_folders == *folders {
            return;
        }
        let mut next = (*current).clone();
        next.shared_folders = folders;
        self.publish(&Arc::new(next), &ChangeSet::default());
    }

    pub(super) fn apply_shared_folders(&self, state: &mut BrowserState) {
        if let Some(known) = self.shared.shared_folders.lock().clone() {
            state.shared_folders = known;
        }
    }
}
