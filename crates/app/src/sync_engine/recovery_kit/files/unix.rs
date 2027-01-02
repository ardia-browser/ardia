use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

pub fn root_of_this_user(shared: PathBuf) -> PathBuf {
    root_of(this_user(), shared)
}

pub fn roots_left_by_this_user(shared: &Path) -> Vec<PathBuf> {
    roots_left_by(this_user(), shared)
}

fn this_user() -> u32 {
    unsafe { libc::getuid() }
}

fn owner_of(root: &Path) -> Option<u32> {
    std::fs::symlink_metadata(root).ok().map(|meta| meta.uid())
}

fn own_root(user: u32, shared: &Path) -> PathBuf {
    let mut own = shared.as_os_str().to_owned();
    own.push(format!(" {user}"));
    own.into()
}

fn root_of(user: u32, shared: PathBuf) -> PathBuf {
    if owner_of(&shared).is_some_and(|owner| owner != user) {
        own_root(user, &shared)
    } else {
        shared
    }
}

fn roots_left_by(user: u32, shared: &Path) -> Vec<PathBuf> {
    [shared.to_owned(), own_root(user, shared)]
        .into_iter()
        .filter(|root| owner_of(root) == Some(user))
        .collect()
}

pub fn still_running(pid: u32) -> bool {
    if pid == 0 {
        return false;
    }
    let Ok(pid) = libc::pid_t::try_from(pid) else {
        return false;
    };
    let answered = unsafe { libc::kill(pid, 0) };
    answered == 0 || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_kit_folder_another_user_made_first_leaves_this_user_their_own() {
        let shared = tempfile::tempdir().unwrap();
        let root = shared.path().join("Ardia Recovery Kit");
        let me = unsafe { libc::getuid() };
        assert_eq!(root_of(me, root.clone()), root);
        std::fs::create_dir(&root).unwrap();
        assert_eq!(root_of(me, root.clone()), root);
        let other = me + 1;
        let own = shared.path().join(format!("Ardia Recovery Kit {other}"));
        assert_eq!(root_of(other, root), own);
    }

    #[test]
    fn cleanup_looks_in_both_folders_this_user_may_have_used_and_no_one_elses() {
        let shared = tempfile::tempdir().unwrap();
        let root = shared.path().join("Ardia Recovery Kit");
        let me = this_user();
        let own = own_root(me, &root);
        assert!(roots_left_by(me, &root).is_empty());
        std::fs::create_dir(&own).unwrap();
        assert_eq!(root_of(me, root.clone()), root);
        assert_eq!(roots_left_by(me, &root), std::slice::from_ref(&own));
        std::fs::create_dir(&root).unwrap();
        assert_eq!(roots_left_by(me, &root), [root.clone(), own]);
        let planted = own_root(me + 1, &root);
        std::fs::create_dir(&planted).unwrap();
        assert_eq!(root_of(me + 1, root.clone()), planted);
        assert!(roots_left_by(me + 1, &root).is_empty());
    }
}
