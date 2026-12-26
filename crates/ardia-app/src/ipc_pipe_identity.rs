use std::os::windows::io::AsRawHandle;
use std::ptr::null_mut;

use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, HLOCAL, LocalFree};
use windows_sys::Win32::Security::Authorization::ConvertSidToStringSidW;
use windows_sys::Win32::Security::{IsValidSid, PSID};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_ID_INFO, FileIdInfo, GetFileInformationByHandleEx,
};
use windows_sys::Win32::System::Pipes::{GetNamedPipeClientProcessId, GetNamedPipeServerProcessId};
use windows_sys::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};

struct Owned(HANDLE);

impl Drop for Owned {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { CloseHandle(self.0) };
        }
    }
}

pub use ardia_fs::windows_identity::{current_user, process_user};

pub fn sid_string(sid: &[u8]) -> Option<String> {
    if sid.len() < 8
        || sid.len() < 8 + 4 * usize::from(sid[1])
        || unsafe { IsValidSid(sid.as_ptr() as PSID) } == 0
    {
        return None;
    }
    let mut text: *mut u16 = null_mut();
    if unsafe { ConvertSidToStringSidW(sid.as_ptr() as PSID, &mut text) } == 0 || text.is_null() {
        return None;
    }
    let mut length = 0usize;
    while unsafe { *text.add(length) } != 0 {
        length += 1;
    }
    let out = String::from_utf16(unsafe { std::slice::from_raw_parts(text, length) }).ok();
    unsafe { LocalFree(text as HLOCAL) };
    out
}

pub fn process_image(pid: u32) -> Option<std::path::PathBuf> {
    if pid == 0 {
        return None;
    }
    let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if process.is_null() {
        return None;
    }
    let process = Owned(process);
    let mut buffer = vec![0u16; 32 * 1024];
    let mut length = buffer.len() as u32;
    let named = unsafe {
        QueryFullProcessImageNameW(
            process.0,
            PROCESS_NAME_WIN32,
            buffer.as_mut_ptr(),
            &mut length,
        )
    };
    if named == 0 || length == 0 || length as usize > buffer.len() {
        return None;
    }
    String::from_utf16(&buffer[..length as usize])
        .ok()
        .map(std::path::PathBuf::from)
}

fn file_id(file: &std::fs::File) -> Option<(u64, [u8; 16])> {
    let mut info = FILE_ID_INFO::default();
    let read = unsafe {
        GetFileInformationByHandleEx(
            file.as_raw_handle(),
            FileIdInfo,
            (&mut info as *mut FILE_ID_INFO).cast(),
            std::mem::size_of::<FILE_ID_INFO>() as u32,
        )
    };
    (read != 0).then_some((info.VolumeSerialNumber, info.FileId.Identifier))
}

pub fn same_image(left: &std::path::Path, right: &std::path::Path) -> bool {
    let (Ok(left), Ok(right)) = (std::fs::File::open(left), std::fs::File::open(right)) else {
        return false;
    };
    matches!((file_id(&left), file_id(&right)), (Some(a), Some(b)) if a == b)
}

pub fn client_pid(pipe: &impl AsRawHandle) -> Option<u32> {
    let mut pid = 0;
    (unsafe { GetNamedPipeClientProcessId(pipe.as_raw_handle(), &mut pid) } != 0).then_some(pid)
}

pub fn client_is_ardia(pipe: &impl AsRawHandle) -> bool {
    let mut pid = 0u32;
    if (unsafe { GetNamedPipeClientProcessId(pipe.as_raw_handle(), &mut pid) }) == 0 {
        return false;
    }
    match (process_image(pid), std::env::current_exe()) {
        (Some(client), Ok(own)) => same_image(&client, &own),
        _ => false,
    }
}

pub fn client_is(pipe: &impl AsRawHandle, user: &[u8]) -> bool {
    let mut pid = 0u32;
    (unsafe { GetNamedPipeClientProcessId(pipe.as_raw_handle(), &mut pid) }) != 0
        && process_user(pid).is_some_and(|peer| peer == user)
}

pub fn server_is(pipe: &impl AsRawHandle, user: &[u8], owner: u32) -> bool {
    let mut pid = 0u32;
    (unsafe { GetNamedPipeServerProcessId(pipe.as_raw_handle(), &mut pid) }) != 0
        && pid == owner
        && process_user(pid).is_some_and(|peer| peer == user)
}
