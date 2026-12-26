use std::ffi::CString;
use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::path::Path;

fn c_name(name: &str) -> io::Result<CString> {
    CString::new(name)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "a name holds a NUL byte"))
}

fn adopt(fd: libc::c_int) -> io::Result<OwnedFd> {
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(unsafe { OwnedFd::from_raw_fd(fd) })
}

const DIR_FLAGS: libc::c_int =
    libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC;

pub fn open_dir(path: &Path) -> io::Result<OwnedFd> {
    let path = c_name(&path.to_string_lossy())?;
    adopt(unsafe { libc::open(path.as_ptr(), DIR_FLAGS) })
}

pub fn open_child(dir: RawFd, name: &str) -> io::Result<OwnedFd> {
    let name = c_name(name)?;
    adopt(unsafe { libc::openat(dir, name.as_ptr(), DIR_FLAGS) })
}

pub fn names(dir: RawFd) -> io::Result<Vec<String>> {
    let copy = ardia_fs::posix::listing_copy(dir);
    if copy < 0 {
        return Err(io::Error::last_os_error());
    }
    let listing = unsafe { libc::fdopendir(copy) };
    if listing.is_null() {
        unsafe { libc::close(copy) };
        return Err(io::Error::last_os_error());
    }
    let mut names = Vec::new();
    loop {
        let entry = unsafe { libc::readdir(listing) };
        if entry.is_null() {
            break;
        }
        let name = unsafe { std::ffi::CStr::from_ptr((*entry).d_name.as_ptr()) };
        if let Ok(name) = name.to_str()
            && name != "."
            && name != ".."
        {
            names.push(name.to_owned());
        }
    }
    unsafe { libc::closedir(listing) };
    Ok(names)
}

pub fn stat(dir: RawFd, name: &str) -> Option<libc::stat> {
    let name = c_name(name).ok()?;
    let mut stat = std::mem::MaybeUninit::<libc::stat>::uninit();
    let found = unsafe {
        libc::fstatat(
            dir,
            name.as_ptr(),
            stat.as_mut_ptr(),
            libc::AT_SYMLINK_NOFOLLOW,
        )
    };
    (found == 0).then(|| unsafe { stat.assume_init() })
}

pub fn is_file(stat: &libc::stat) -> bool {
    stat.st_mode & libc::S_IFMT == libc::S_IFREG
}

pub fn unlink(dir: RawFd, name: &str) -> io::Result<()> {
    let name = c_name(name)?;
    if unsafe { libc::unlinkat(dir, name.as_ptr(), 0) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

pub fn read_small(dir: RawFd, name: &str, cap: u64) -> Option<Vec<u8>> {
    use std::io::Read;
    let name = c_name(name).ok()?;
    let fd = unsafe {
        libc::openat(
            dir,
            name.as_ptr(),
            libc::O_RDONLY | libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC,
        )
    };
    let file = std::fs::File::from(adopt(fd).ok()?);
    let meta = file.metadata().ok()?;
    if !meta.is_file() || meta.len() > cap {
        return None;
    }
    let mut bytes = Vec::new();
    (&file).take(cap + 1).read_to_end(&mut bytes).ok()?;
    (bytes.len() as u64 <= cap).then_some(bytes)
}

pub fn sync(dir: &OwnedFd) -> io::Result<()> {
    if unsafe { libc::fsync(dir.as_raw_fd()) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}
