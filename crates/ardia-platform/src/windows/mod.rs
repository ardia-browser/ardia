use crate::{HostCapabilities, OsKind};

pub(crate) const fn os_kind() -> OsKind {
    OsKind::Windows
}

pub(crate) const fn capabilities() -> HostCapabilities {
    HostCapabilities::for_os(OsKind::Windows)
}

pub(crate) fn set_thread_role(role: crate::scheduling::ThreadRole) -> std::io::Result<()> {
    use crate::scheduling::ThreadRole;
    use windows_sys::Win32::System::Threading::{
        GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_ABOVE_NORMAL,
        THREAD_PRIORITY_BELOW_NORMAL,
    };
    let priority = match role {
        ThreadRole::Interactive => THREAD_PRIORITY_ABOVE_NORMAL,
        ThreadRole::Utility => THREAD_PRIORITY_BELOW_NORMAL,
    };
    if unsafe { SetThreadPriority(GetCurrentThread(), priority) } != 0 {
        Ok(())
    } else {
        Err(std::io::Error::last_os_error())
    }
}

pub(crate) struct Raised;

pub(crate) fn raise(thread: &std::thread::JoinHandle<()>) -> std::io::Result<Raised> {
    use windows_sys::Win32::System::Threading::THREAD_PRIORITY_ABOVE_NORMAL;
    set_priority(thread, THREAD_PRIORITY_ABOVE_NORMAL).map(|()| Raised)
}

pub(crate) fn lower(thread: &std::thread::JoinHandle<()>) -> std::io::Result<()> {
    use windows_sys::Win32::System::Threading::THREAD_PRIORITY_BELOW_NORMAL;
    set_priority(thread, THREAD_PRIORITY_BELOW_NORMAL)
}

fn set_priority(thread: &std::thread::JoinHandle<()>, priority: i32) -> std::io::Result<()> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::System::Threading::SetThreadPriority;
    if unsafe { SetThreadPriority(thread.as_raw_handle(), priority) } != 0 {
        Ok(())
    } else {
        Err(std::io::Error::last_os_error())
    }
}

pub(crate) fn drained<T>(work: impl FnOnce() -> T) -> T {
    work()
}

#[cfg(test)]
mod tests {
    use crate::{HostCapabilities, NativePlatformCapabilities, OsKind, conformance};

    #[test]
    fn a_background_thread_runs_above_normal_programs_only_while_someone_waits_for_it() {
        use crate::scheduling::BackgroundThread;
        use windows_sys::Win32::System::Threading::{
            GetCurrentThread, GetThreadPriority, THREAD_PRIORITY_ABOVE_NORMAL,
            THREAD_PRIORITY_BELOW_NORMAL,
        };
        let (ask, asked) = std::sync::mpsc::channel::<()>();
        let (tell, told) = std::sync::mpsc::channel();
        let thread = BackgroundThread::spawn("waited-for", move || {
            while asked.recv().is_ok() {
                tell.send(unsafe { GetThreadPriority(GetCurrentThread()) })
                    .unwrap();
            }
        })
        .unwrap();
        let priority = || {
            ask.send(()).unwrap();
            told.recv().unwrap()
        };
        assert_eq!(priority(), THREAD_PRIORITY_BELOW_NORMAL);
        let first = thread.hurried();
        let second = thread.hurried();
        assert_eq!(priority(), THREAD_PRIORITY_ABOVE_NORMAL);
        drop(first);
        assert_eq!(priority(), THREAD_PRIORITY_ABOVE_NORMAL);
        drop(second);
        assert_eq!(priority(), THREAD_PRIORITY_BELOW_NORMAL);
        drop(ask);
        thread.join().unwrap();
    }

    #[test]
    fn windows_backend_reports_windows_capabilities() {
        assert_eq!(super::os_kind(), OsKind::Windows);
        assert_eq!(
            super::capabilities(),
            HostCapabilities::for_os(OsKind::Windows)
        );
        conformance::assert_capabilities_provider(&NativePlatformCapabilities);
    }
}
