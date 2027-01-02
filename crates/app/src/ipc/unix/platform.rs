use crate::ipc::socket::Access;
use std::os::fd::AsRawFd;
use std::os::unix::net::UnixStream;
use std::path::Path;

pub fn extended_access(_: std::os::raw::c_int) -> Access {
    Access::None
}

pub fn others_can_modify(_: &std::path::Path) -> Access {
    Access::None
}

pub fn clear(_: std::os::raw::c_int) -> bool {
    false
}

pub(crate) fn ignores_ownership(_: std::os::raw::c_int) -> Option<bool> {
    Some(false)
}

pub(crate) fn repair_owned_lock_mode(path: &Path) -> bool {
    use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};

    let Ok(lock) = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_PATH | libc::O_NOFOLLOW | libc::O_CLOEXEC)
        .open(path)
    else {
        return false;
    };
    let Ok(meta) = lock.metadata() else {
        return false;
    };
    if !meta.is_file() || meta.nlink() != 1 || meta.uid() != unsafe { libc::geteuid() } {
        return false;
    }
    std::fs::set_permissions(
        format!("/proc/self/fd/{}", lock.as_raw_fd()),
        std::fs::Permissions::from_mode(0o600),
    )
    .is_ok()
}

pub(crate) fn peer_uid(stream: &UnixStream) -> Option<libc::uid_t> {
    let mut cred: libc::ucred = unsafe { std::mem::zeroed() };
    let mut length = std::mem::size_of::<libc::ucred>() as libc::socklen_t;
    let got = unsafe {
        libc::getsockopt(
            stream.as_raw_fd(),
            libc::SOL_SOCKET,
            libc::SO_PEERCRED,
            (&mut cred as *mut libc::ucred).cast(),
            &mut length,
        )
    };
    (got == 0).then_some(cred.uid)
}
