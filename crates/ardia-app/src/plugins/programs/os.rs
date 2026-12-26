pub(super) use crate::platform::program_layout::{USES_BROWSER_LAUNCHER, program_dirs};
pub use imp::*;

use super::Swapped;

#[cfg(unix)]
pub(super) mod ardia_launcher;

#[cfg(any(windows, test))]
pub mod cmd;

#[cfg(unix)]
#[path = "os/platform/unix.rs"]
mod imp;

#[cfg(windows)]
#[path = "os/platform/windows.rs"]
mod imp;

#[cfg(test)]
mod tests {
    use super::cmd::{LAUNCHER_IO, once_free, read_bytes};
    use std::io::{self, Read};

    #[test]
    fn a_launcher_swap_waits_only_for_a_file_that_may_come_free() {
        let run = |code: i32, free_after: usize| {
            let (mut tries, mut waited) = (0, 0);
            let outcome = once_free(
                || {
                    tries += 1;
                    if tries > free_after {
                        Ok(())
                    } else {
                        Err(io::Error::from_raw_os_error(code))
                    }
                },
                |_| waited += 1,
            );
            (outcome.is_ok(), waited)
        };
        for busy in [32, 6800] {
            assert_eq!(run(busy, 0), (true, 0));
            assert_eq!(run(busy, 6), (true, 6));
            assert_eq!(run(busy, 7), (false, 6), "it gives up");
        }
        assert_eq!(run(2, 1), (false, 0), "a missing file is no wait");
    }

    #[test]
    fn launcher_read_excludes_transactions_from_open_through_close() {
        struct Reader;

        impl Read for Reader {
            fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
                assert!(LAUNCHER_IO.try_write().is_none());
                Ok(0)
            }
        }

        impl Drop for Reader {
            fn drop(&mut self) {
                assert!(LAUNCHER_IO.try_write().is_none());
            }
        }

        let bytes = read_bytes(
            || {
                assert!(LAUNCHER_IO.try_write().is_none());
                Ok((Reader, 0))
            },
            |_| panic!(),
        )
        .unwrap();
        assert!(bytes.is_empty());
    }
}
