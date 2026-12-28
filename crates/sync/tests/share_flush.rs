#![cfg(all(unix, target_env = "gnu"))]

use state::sync_engine::sync_core::{SyncKeys, new_file_id};
use sync::store::durable::{RealFs, write_atomic};
use sync::vault::{PlainFolders, Vault};
use std::sync::Arc;

#[unsafe(no_mangle)]
extern "C" fn fsync(fd: libc::c_int) -> libc::c_int {
    let mut found: libc::stat = unsafe { std::mem::zeroed() };
    let file = unsafe { libc::fstat(fd, &mut found) } == 0
        && found.st_mode & libc::S_IFMT == libc::S_IFREG;
    if file && unsafe { libc::fcntl(fd, libc::F_GETFL) } & libc::O_ACCMODE == libc::O_RDONLY {
        unsafe { *libc::__errno_location() = libc::EACCES };
        return -1;
    }
    unsafe { libc::syscall(libc::SYS_fsync, fd) as libc::c_int }
}

#[test]
fn a_record_is_saved_on_a_share_that_refuses_to_flush_a_read_only_handle() {
    let folder = tempfile::tempdir().unwrap();
    let keys = Arc::new(SyncKeys::new(&[7; 32]));
    let vault = Vault::new(folder.path(), keys, Arc::new(PlainFolders));
    vault.create_chain().unwrap();
    let id = new_file_id().unwrap();

    assert_eq!(vault.write_with_id("app", b"{}", &id), Ok(()));

    let saved = vault.read_scope("app", &Default::default()).unwrap();
    assert_eq!(saved.files, [(id, "{}".to_owned())]);
}

#[test]
fn a_stored_file_is_saved_on_a_share_that_refuses_to_flush_a_read_only_handle() {
    let folder = tempfile::tempdir().unwrap();

    write_atomic(&RealFs, folder.path(), "state", b"saved").unwrap();

    assert_eq!(
        std::fs::read(folder.path().join("state")).unwrap(),
        b"saved"
    );
}
