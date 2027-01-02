use crate::store::durable::full_flush_may_fall_back;
use std::fs::File;
use std::io;
use std::os::fd::AsRawFd;

pub(crate) fn full_fsync(file: &File) -> io::Result<()> {
    if cfg!(test) {
        return plain_fsync(file);
    }
    drive_fsync(file)
}

fn drive_fsync(file: &File) -> io::Result<()> {
    let done = unsafe { libc::fcntl(file.as_raw_fd(), libc::F_FULLFSYNC) };
    if done != -1 {
        return Ok(());
    }
    let problem = io::Error::last_os_error();
    let refused = problem.raw_os_error().is_some_and(full_flush_may_fall_back);
    if !refused || file.metadata()?.is_dir() {
        return Err(problem);
    }
    plain_fsync(file)
}

fn plain_fsync(file: &File) -> io::Result<()> {
    if unsafe { libc::fsync(file.as_raw_fd()) } == -1 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::os::fd::{FromRawFd, OwnedFd};

    #[test]
    fn the_shipped_flush_reaches_the_drive_for_files_and_folders() {
        let folder = tempfile::tempdir().unwrap();
        let mut file = File::create(folder.path().join("state")).unwrap();
        file.write_all(b"saved").unwrap();
        drive_fsync(&file).unwrap();
        drive_fsync(&File::open(folder.path()).unwrap()).unwrap();
    }

    #[test]
    fn a_handle_that_cannot_be_flushed_is_an_error_from_both_flushes() {
        let mut ends = [0; 2];
        assert_eq!(unsafe { libc::pipe(ends.as_mut_ptr()) }, 0);
        let [read, write] = ends.map(|end| unsafe { OwnedFd::from_raw_fd(end) });
        drop(read);
        let pipe = File::from(write);
        assert!(drive_fsync(&pipe).is_err());
        assert!(plain_fsync(&pipe).is_err());
    }
}
