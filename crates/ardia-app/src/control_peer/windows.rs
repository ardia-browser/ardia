use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};

use sha2::{Digest, Sha256};
use windows_sys::Win32::Foundation::FILETIME;
use windows_sys::Win32::System::Threading::{
    GetExitCodeProcess, GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
};

use crate::control_peer::{ControlPeer, PeerToken, token_for};

pub(crate) fn process_token(pid: u32) -> Option<PeerToken> {
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if handle.is_null() {
        return None;
    }
    let process = unsafe { OwnedHandle::from_raw_handle(handle) };
    let mut status = 0;
    let mut creation = FILETIME::default();
    let mut exit = FILETIME::default();
    let mut kernel = FILETIME::default();
    let mut user = FILETIME::default();
    if unsafe {
        GetProcessTimes(
            process.as_raw_handle(),
            &mut creation,
            &mut exit,
            &mut kernel,
            &mut user,
        )
    } == 0
        || unsafe { GetExitCodeProcess(process.as_raw_handle(), &mut status) } == 0
        || status != windows_sys::Win32::Foundation::STILL_ACTIVE as u32
    {
        return None;
    }
    token_for(
        0,
        0,
        pid as i32,
        (u64::from(creation.dwHighDateTime) << 32) | u64::from(creation.dwLowDateTime),
    )
}

pub fn alive(token: &PeerToken) -> bool {
    process_token(token.pid() as u32).as_ref() == Some(token)
}

pub fn resolve(token: &PeerToken) -> ControlPeer {
    let mut peer = ControlPeer::unknown(token.pid());
    let Some(path) = crate::ipc::socket::identity::process_image(token.pid() as u32) else {
        return peer;
    };
    let Ok(mut file) = std::fs::File::open(&path) else {
        return peer;
    };
    let mut digest = Sha256::new();
    let mut buffer = [0u8; 16384];
    loop {
        match std::io::Read::read(&mut file, &mut buffer) {
            Ok(0) => break,
            Ok(n) => digest.update(&buffer[..n]),
            Err(_) => return peer,
        }
    }
    if alive(token) {
        peer.path = path.to_str().map(|p| p.replace('\\', "/"));
        peer.cdhash = Some(format!("{:x}", digest.finalize()));
    }
    peer
}

pub fn resolve_self() -> ControlPeer {
    ControlPeer::unknown(std::process::id() as i32)
}

pub(crate) fn own_executable() -> Option<String> {
    std::env::current_exe()
        .ok()?
        .into_os_string()
        .into_string()
        .ok()
}

pub fn signed_for_distribution() -> bool {
    false
}
