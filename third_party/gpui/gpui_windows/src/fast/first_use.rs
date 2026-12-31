use std::{mem::size_of, thread::JoinHandle};

use gpui_util::ResultExt;
use windows::{
    Win32::{
        Foundation::HMODULE,
        System::{
            LibraryLoader::{
                GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS,
                GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT, GetModuleHandleExW,
                LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
            },
            Memory::{PrefetchVirtualMemory, WIN32_MEMORY_RANGE_ENTRY},
            ProcessStatus::{K32GetModuleInformation, MODULEINFO},
            Threading::GetCurrentProcess,
        },
    },
    core::{PCWSTR, Result, w},
};

const FIRST_WINDOW_LIBRARIES: [PCWSTR; 8] = [
    w!("TextShaping.dll"),
    w!("UIAutomationCore.dll"),
    w!("CoreMessaging.dll"),
    w!("CoreUIComponents.dll"),
    w!("twinapi.appcore.dll"),
    w!("DirectManipulation.dll"),
    w!("DataExchange.dll"),
    w!("sxs.dll"),
];

pub(crate) struct FirstUse(Option<JoinHandle<()>>);

impl FirstUse {
    pub(crate) fn start() -> Self {
        let worker = std::thread::Builder::new()
            .name("FirstUse".to_owned())
            .spawn(|| {
                own_module().and_then(read_ahead).log_err();
                for library in FIRST_WINDOW_LIBRARIES {
                    unsafe { LoadLibraryExW(library, None, LOAD_LIBRARY_SEARCH_SYSTEM32) }
                        .and_then(read_ahead)
                        .log_err();
                }
            })
            .log_err();
        Self(worker)
    }
}

impl Drop for FirstUse {
    fn drop(&mut self) {
        if let Some(worker) = self.0.take()
            && worker.join().is_err()
        {
            log::error!("the thread that loads the first window's libraries panicked");
        }
    }
}

fn own_module() -> Result<HMODULE> {
    let mut module = HMODULE::default();
    unsafe {
        GetModuleHandleExW(
            GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
            PCWSTR(own_module as *const u16),
            &mut module,
        )?;
    }
    Ok(module)
}

fn read_ahead(module: HMODULE) -> Result<()> {
    let mut image = MODULEINFO::default();
    unsafe {
        K32GetModuleInformation(
            GetCurrentProcess(),
            module,
            &mut image,
            size_of::<MODULEINFO>() as u32,
        )
        .ok()?;
        PrefetchVirtualMemory(
            GetCurrentProcess(),
            &[WIN32_MEMORY_RANGE_ENTRY {
                VirtualAddress: image.lpBaseOfDll,
                NumberOfBytes: image.SizeOfImage as usize,
            }],
            0,
        )
    }
}

#[cfg(test)]
mod tests {
    use std::process::Command;

    use windows::Win32::System::LibraryLoader::GetModuleHandleW;

    use super::{FIRST_WINDOW_LIBRARIES, FirstUse, own_module, read_ahead};
    use crate::WindowsPlatform;

    const CHILD: &str = "GPUI_FIRST_USE_CHILD";

    fn missing() -> Vec<String> {
        FIRST_WINDOW_LIBRARIES
            .iter()
            .filter(|library| unsafe { GetModuleHandleW(**library) }.is_err())
            .map(|library| unsafe { library.to_string() }.unwrap())
            .collect()
    }

    #[test]
    #[allow(clippy::disallowed_methods)]
    fn an_attached_platform_loads_what_the_first_window_needs_on_another_thread() {
        if std::env::var_os(CHILD).is_some() {
            assert!(!missing().is_empty(), "nothing is loaded before the start");
            let platform = WindowsPlatform::new_attached(|| {}).unwrap();
            platform.finish_first_use();
            assert_eq!(missing(), [""; 0], "the first window loads these itself");
            return;
        }
        let output = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "--nocapture"])
            .arg("fast::first_use::tests::an_attached_platform_loads_what_the_first_window_needs_on_another_thread")
            .env(CHILD, "1")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
    }

    #[test]
    fn this_program_can_be_read_ahead_while_it_runs() {
        read_ahead(own_module().unwrap()).unwrap();
        drop((FirstUse::start(), FirstUse::start()));
    }
}
