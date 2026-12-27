use std::io;
use std::os::windows::io::AsRawHandle;
use std::process::{Child, Command, Stdio};

use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
    SetInformationJobObject, TerminateJobObject,
};

use super::EngineChannel;

pub(super) struct Tree(Job);

pub(super) fn spawn(mut command: Command) -> io::Result<(Child, Tree, EngineChannel)> {
    command.stdin(Stdio::piped()).stdout(Stdio::piped());
    let job = Job::new()?;
    let mut child = command.spawn()?;
    if let Err(error) = job.assign(&child) {
        let _ = child.kill();
        let _ = child.wait();
        return Err(error);
    }
    let (Some(writer), Some(reader)) = (child.stdin.take(), child.stdout.take()) else {
        let _ = child.kill();
        let _ = child.wait();
        return Err(io::Error::other("engine process has no stdio pipes"));
    };
    Ok((
        child,
        Tree(job),
        EngineChannel {
            reader: Box::new(reader),
            writer: Box::new(writer),
        },
    ))
}

pub fn engine_side_channel() -> io::Result<EngineChannel> {
    Ok(EngineChannel {
        reader: Box::new(io::stdin()),
        writer: Box::new(io::stdout()),
    })
}

impl Tree {
    pub(super) fn signal(&self, child: &mut Child, reaped: bool) -> io::Result<()> {
        if self.0.terminate() {
            return Ok(());
        }
        match child.kill() {
            Ok(()) => Ok(()),
            Err(_) if reaped => Ok(()),
            Err(error) => Err(error),
        }
    }
}

struct Job {
    handle: HANDLE,
}

unsafe impl Send for Job {}

impl Job {
    fn new() -> io::Result<Self> {
        let handle = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
        if handle.is_null() {
            return Err(io::Error::last_os_error());
        }
        let job = Job { handle };
        let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { std::mem::zeroed() };
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        let size = u32::try_from(std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>())
            .map_err(io::Error::other)?;
        let ok = unsafe {
            SetInformationJobObject(
                job.handle,
                JobObjectExtendedLimitInformation,
                (&raw const limits).cast(),
                size,
            )
        };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(job)
    }

    fn assign(&self, child: &Child) -> io::Result<()> {
        let ok = unsafe { AssignProcessToJobObject(self.handle, child.as_raw_handle() as HANDLE) };
        if ok == 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(())
        }
    }

    fn terminate(&self) -> bool {
        unsafe { TerminateJobObject(self.handle, 1) != 0 }
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.handle);
        }
    }
}
