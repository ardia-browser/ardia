use std::ffi::{CStr, CString};
use std::fs::File;
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

use ::fs::atomic::{CopyMode, copy_file_at};

use crate::bundle_icon::{
    CUSTOM_ICON_FILE, FINDER_INFO, HAS_CUSTOM_ICON_BIT, HAS_CUSTOM_ICON_BYTE, custom_icon_path,
    finder_info_has_custom_icon, has_custom_icon,
};

fn read_finder_info(path: &CStr, name: &CStr) -> ([u8; 32], isize) {
    let mut info = [0u8; 32];
    let read = unsafe {
        libc::getxattr(
            path.as_ptr(),
            name.as_ptr(),
            info.as_mut_ptr().cast(),
            info.len(),
            0,
            libc::XATTR_NOFOLLOW,
        )
    };
    (info, read)
}

pub fn has_custom_icon_flag(bundle: &Path) -> bool {
    let (Ok(path), Ok(name)) = (
        CString::new(bundle.as_os_str().as_bytes()),
        CString::new(FINDER_INFO),
    ) else {
        return false;
    };
    let (info, read) = read_finder_info(&path, &name);
    read > 0 && finder_info_has_custom_icon(&info[..read as usize])
}

pub fn clear_bare_custom_icon_flag(bundle: &Path) -> bool {
    let (Ok(path), Ok(name)) = (
        CString::new(bundle.as_os_str().as_bytes()),
        CString::new(FINDER_INFO),
    ) else {
        return false;
    };
    let (mut info, read) = read_finder_info(&path, &name);
    if read < 0 {
        let absent = std::io::Error::last_os_error().raw_os_error() == Some(libc::ENOATTR);
        return absent && !has_custom_icon(bundle);
    }
    if !finder_info_has_custom_icon(&info[..read as usize]) {
        return !has_custom_icon(bundle);
    }
    if has_custom_icon(bundle) {
        return false;
    }
    info[HAS_CUSTOM_ICON_BYTE] &= !HAS_CUSTOM_ICON_BIT;
    unsafe {
        libc::setxattr(
            path.as_ptr(),
            name.as_ptr(),
            info.as_ptr().cast(),
            read as usize,
            0,
            libc::XATTR_REPLACE | libc::XATTR_NOFOLLOW,
        ) == 0
    }
}

pub fn set_custom_icon_flag(bundle: &Path) -> io::Result<()> {
    let path = CString::new(bundle.as_os_str().as_bytes())?;
    let name = CString::new(FINDER_INFO)?;
    let (mut info, read) = read_finder_info(&path, &name);
    if read < 0 {
        let problem = io::Error::last_os_error();
        if problem.raw_os_error() != Some(libc::ENOATTR) {
            return Err(problem);
        }
    }
    info[HAS_CUSTOM_ICON_BYTE] |= HAS_CUSTOM_ICON_BIT;
    let set = unsafe {
        libc::setxattr(
            path.as_ptr(),
            name.as_ptr(),
            info.as_ptr().cast(),
            info.len(),
            0,
            libc::XATTR_NOFOLLOW,
        )
    };
    if set == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

pub fn clear_custom_icon(bundle: &Path) -> io::Result<()> {
    match std::fs::remove_file(custom_icon_path(bundle)) {
        Err(problem) if problem.kind() != io::ErrorKind::NotFound => return Err(problem),
        _ => {}
    }
    if clear_bare_custom_icon_flag(bundle) {
        Ok(())
    } else {
        Err(io::Error::other("its Finder icon flag couldn't be cleared"))
    }
}

pub fn copy_custom_icon(from: &Path, to: &Path) -> io::Result<()> {
    let icon = File::open(custom_icon_path(from))?;
    let bundle = File::open(to)?;
    clear_custom_icon(to)?;
    set_custom_icon_flag(to)?;
    copy_file_at(&icon, &bundle, CUSTOM_ICON_FILE, CopyMode::PreserveMetadata).inspect_err(|_| {
        clear_bare_custom_icon_flag(to);
    })
}

#[cfg(test)]
#[path = "tests/macos.rs"]
mod tests;
