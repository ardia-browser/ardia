use std::io;
use std::time::Duration;

use windows_sys::Wdk::Storage::FileSystem as nt;
use windows_sys::Win32::Foundation as win;
use windows_sys::Win32::Storage::FileSystem as fs;

use super::{Folder, absent, contents, is_staged_write};

const PAUSES_MS: [u64; 8] = [1, 2, 4, 8, 16, 32, 64, 128];

impl Folder {
    pub fn read_bounded(&self, name: &str, limit: usize) -> io::Result<Option<Vec<u8>>> {
        self.read_once_swapped(name, limit, std::thread::sleep)
    }

    fn read_once_swapped(
        &self,
        name: &str,
        limit: usize,
        pause: impl FnMut(Duration),
    ) -> io::Result<Option<Vec<u8>>> {
        self.once_swapped(name, || self.open_regular(name), pause)?
            .map(|file| contents(file, limit))
            .transpose()
    }

    fn once_swapped<T>(
        &self,
        name: &str,
        look: impl Fn() -> io::Result<T>,
        mut pause: impl FnMut(Duration),
    ) -> io::Result<Option<T>> {
        for wait in PAUSES_MS {
            if let Some(found) = absent(look())? {
                return Ok(Some(found));
            }
            if !self.is_swapping(name, self.names()) {
                break;
            }
            pause(Duration::from_millis(wait));
        }
        absent(look())
    }

    fn is_swapping(&self, name: &str, listing: io::Result<Vec<String>>) -> bool {
        listing.unwrap_or_default().iter().any(|listed| {
            listed.eq_ignore_ascii_case(name) || is_staged_write(listed) && self.is_held(listed)
        })
    }

    fn is_held(&self, staged: &str) -> bool {
        let alone = self.open_entry_shared(
            staged,
            fs::FILE_GENERIC_READ,
            nt::FILE_OPEN,
            nt::FILE_NON_DIRECTORY_FILE,
            fs::FILE_SHARE_READ,
        );
        alone.is_err_and(|error| {
            error.kind() == io::ErrorKind::NotFound
                || error.raw_os_error() == Some(win::ERROR_SHARING_VIOLATION as i32)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};

    fn folder(dir: &tempfile::TempDir) -> Folder {
        Folder::open(&std::fs::canonicalize(dir.path()).unwrap()).unwrap()
    }

    fn staged(folder: &Folder) -> (String, std::fs::File) {
        let name = format!(".replace-{}", uuid::Uuid::new_v4().simple());
        let access = fs::FILE_GENERIC_WRITE | fs::DELETE;
        let file = folder
            .entry(&name, access, nt::FILE_CREATE, nt::FILE_NON_DIRECTORY_FILE)
            .unwrap();
        (name, file)
    }

    #[test]
    fn a_name_missing_during_its_swap_is_read_once_the_swap_ends() {
        let dir = tempfile::tempdir().unwrap();
        let folder = folder(&dir);
        let (name, file) = staged(&folder);
        let swap = RefCell::new(Some(file));
        let pauses = Cell::new(0);
        let read = folder
            .read_once_swapped("current", 64, |_| {
                pauses.set(pauses.get() + 1);
                if pauses.get() == 3 {
                    std::fs::write(dir.path().join(&name), b"2.0.0").unwrap();
                    drop(swap.take());
                    folder.rename(&name, "current").unwrap();
                }
            })
            .unwrap();
        assert_eq!(read.as_deref(), Some(&b"2.0.0"[..]));
        assert_eq!(pauses.get(), 3);
    }

    #[test]
    fn a_missing_name_is_missing_at_once_unless_a_swap_runs() {
        let dir = tempfile::tempdir().unwrap();
        let folder = folder(&dir);
        folder.replace("other", b"1.0.0").unwrap();
        let read = folder.read_once_swapped("current", 64, |_| panic!("nothing to wait for"));
        assert!(read.unwrap().is_none());
        drop(staged(&folder));
        let read = folder.read_once_swapped("current", 64, |_| panic!("its writer is gone"));
        assert!(read.unwrap().is_none());
    }

    #[test]
    fn readers_that_look_at_a_leftover_together_dont_take_each_other_for_its_writer() {
        let dir = tempfile::tempdir().unwrap();
        let folder = folder(&dir);
        let (name, writer) = staged(&folder);
        assert!(folder.is_held(&name));
        drop(writer);
        let _other_reader = folder
            .open_entry_shared(
                &name,
                fs::FILE_GENERIC_READ,
                nt::FILE_OPEN,
                nt::FILE_NON_DIRECTORY_FILE,
                fs::FILE_SHARE_READ,
            )
            .unwrap();
        assert!(!folder.is_held(&name));
    }

    #[test]
    fn a_folder_that_cant_be_listed_shows_no_swap() {
        let dir = tempfile::tempdir().unwrap();
        let folder = folder(&dir);
        assert!(!folder.is_swapping("current", Err(io::ErrorKind::PermissionDenied.into())));
        assert!(folder.is_swapping("current", Ok(vec!["CURRENT".into()])));
    }

    #[test]
    fn a_swap_that_never_ends_is_waited_for_a_quarter_second() {
        let dir = tempfile::tempdir().unwrap();
        let folder = folder(&dir);
        let _swap = staged(&folder);
        let waited = Cell::new(Duration::ZERO);
        let read = folder.read_once_swapped("current", 64, |pause| {
            waited.set(waited.get() + pause);
        });
        assert!(read.unwrap().is_none());
        assert_eq!(waited.get(), Duration::from_millis(255));
    }
}
