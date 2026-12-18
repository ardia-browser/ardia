use super::*;

pub(super) fn kind_by_content_type(extension: &str) -> Option<FileMediaKind> {
    use objc2_foundation::NSString;
    use objc2_uniform_type_identifiers::UTType;

    objc2::rc::autoreleasepool(|_| {
        let kind = UTType::typeWithFilenameExtension(&NSString::from_str(extension))?;
        let conforms = |identifier: &str| {
            UTType::typeWithIdentifier(&NSString::from_str(identifier))
                .is_some_and(|wanted| kind.conformsToType(&wanted))
        };
        if conforms("public.image") {
            Some(FileMediaKind::Image)
        } else if conforms("public.movie") {
            Some(FileMediaKind::Video)
        } else if conforms("public.audio") {
            Some(FileMediaKind::Audio)
        } else {
            None
        }
    })
}

pub(super) fn added_to_folder_ms(path: &Path) -> Option<i64> {
    use std::os::unix::ffi::OsStrExt as _;

    #[repr(C, packed(4))]
    struct AddedReply {
        length: u32,
        returned: libc::attribute_set_t,
        added: libc::timespec,
    }

    let c_path = std::ffi::CString::new(path.as_os_str().as_bytes()).ok()?;
    let mut asked = libc::attrlist {
        bitmapcount: libc::ATTR_BIT_MAP_COUNT,
        reserved: 0,
        commonattr: libc::ATTR_CMN_RETURNED_ATTRS | libc::ATTR_CMN_ADDEDTIME,
        volattr: 0,
        dirattr: 0,
        fileattr: 0,
        forkattr: 0,
    };
    let mut reply = std::mem::MaybeUninit::<AddedReply>::zeroed();
    let answered = unsafe {
        libc::getattrlist(
            c_path.as_ptr(),
            (&raw mut asked).cast(),
            reply.as_mut_ptr().cast(),
            std::mem::size_of::<AddedReply>(),
            libc::FSOPT_NOFOLLOW,
        )
    };
    if answered != 0 {
        return None;
    }
    let reply = unsafe { reply.assume_init() };
    let returned = reply.returned.commonattr;
    if returned & libc::ATTR_CMN_ADDEDTIME == 0 {
        return None;
    }
    let added = reply.added;
    let seconds = added.tv_sec;
    let nanos = added.tv_nsec;
    Some(
        seconds
            .saturating_mul(1000)
            .saturating_add(nanos / 1_000_000),
    )
}

pub(super) fn real_path_of(file: &std::fs::File) -> Option<PathBuf> {
    use std::os::fd::AsRawFd as _;
    use std::os::unix::ffi::OsStrExt as _;

    let mut buffer = vec![0u8; libc::PATH_MAX as usize];
    let answered = unsafe { libc::fcntl(file.as_raw_fd(), libc::F_GETPATH, buffer.as_mut_ptr()) };
    if answered == -1 {
        return None;
    }
    let length = buffer.iter().position(|byte| *byte == 0)?;
    Some(PathBuf::from(OsStr::from_bytes(&buffer[..length])))
}

pub(super) fn open_regular_file(path: &Path) -> bool {
    match ardia_engine::macos::platform::open_path(path).block() {
        Ok(opened) => opened,
        Err(problem) => {
            log::warn!("couldn't open a Library file: {problem}");
            false
        }
    }
}
