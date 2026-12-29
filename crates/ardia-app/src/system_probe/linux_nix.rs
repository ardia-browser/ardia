use std::ffi::OsStr;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use ardia_fs::fs_modes::is_runnable_file;
use parking_lot::Mutex;

use crate::platform::linux_login::autostart_fs::{
    LINUX_AUTOSTART_FILE, read_desktop_entry, write_autostart_file,
};
use crate::platform::linux_login::{linux_escape_exec, parse_exec};

const SAVED_PROGRAMS: [&str; 3] = ["bin/ardia", "lib/ardia/ardia", "lib/ardia/ardia-launch"];

pub(super) struct SavedEntry(Mutex<bool>);

impl SavedEntry {
    pub(super) const fn new() -> Self {
        Self(Mutex::new(false))
    }

    pub(super) fn move_once(&self, move_it: impl FnOnce()) {
        let mut settled = self.0.lock();
        if !*settled {
            move_it();
            *settled = true;
        }
    }

    pub(super) fn switch<T>(&self, change: impl FnOnce() -> T) -> T {
        let mut settled = self.0.lock();
        *settled = true;
        change()
    }
}

pub(super) fn package(exe: &Path) -> Option<&Path> {
    super::browser::nix_prefix(exe).filter(|prefix| is_runnable_file(&wrapper(prefix)))
}

pub(super) fn login_command(package: &Path, path: &OsStr) -> PathBuf {
    profile_link(package, path).unwrap_or_else(|| wrapper(package))
}

fn wrapper(package: &Path) -> PathBuf {
    package.join("bin/ardia")
}

fn profile_link(package: &Path, path: &OsStr) -> Option<PathBuf> {
    static SEEN: OnceLock<PathBuf> = OnceLock::new();
    let Some(link) = linked_on_path(package, path) else {
        return SEEN.get().filter(|link| is_runnable_file(link)).cloned();
    };
    let _ = SEEN.set(link.clone());
    Some(link)
}

fn linked_on_path(package: &Path, path: &OsStr) -> Option<PathBuf> {
    let store = package.parent()?;
    let wrapper = wrapper(package).canonicalize().ok()?;
    std::env::split_paths(path)
        .filter(|dir| dir.is_absolute() && !dir.starts_with(store))
        .map(|dir| dir.join("ardia"))
        .find(|link| {
            link.to_str().and_then(linux_escape_exec).is_some()
                && link.canonicalize().is_ok_and(|file| file == wrapper)
                && link.parent().is_some_and(no_other_account_can_write)
        })
}

fn no_other_account_can_write(folder: &Path) -> bool {
    std::fs::metadata(folder).is_ok_and(|meta| {
        meta.mode() & 0o022 == 0 && (meta.uid() == 0 || meta.uid() == unsafe { libc::geteuid() })
    })
}

pub(super) fn repair_saved_entry(autostart: &Path, package: &Path, path: &OsStr) {
    let file = autostart.join(LINUX_AUTOSTART_FILE);
    if !std::fs::symlink_metadata(&file).is_ok_and(|meta| meta.is_file()) {
        return;
    }
    let (Some(text), Some(store)) = (read_desktop_entry(&file), package.parent()) else {
        return;
    };
    let link = profile_link(package, path);
    let lasting = link.is_some();
    let command = link.unwrap_or_else(|| wrapper(package));
    let Some(exec) = command.to_str().and_then(linux_escape_exec) else {
        return;
    };
    let outdated = |program: &str| {
        let program = Path::new(program);
        program != command
            && saved_package(program, store)
                .is_some_and(|saved| lasting || saved == package || !program.exists())
    };
    if let Some(repaired) = with_program(&text, &exec, outdated)
        && write_autostart_file(autostart, &repaired)
    {
        log::info!("open-at-login: moved the saved entry off a Nix store path");
    }
}

fn saved_package(program: &Path, store: &Path) -> Option<PathBuf> {
    let mut parts = program.strip_prefix(store).ok()?.components();
    let name = parts.next()?.as_os_str();
    let inside = parts.as_path();
    let (_hash, package) = name.to_str()?.split_once('-')?;
    (package.starts_with("ardia-")
        && SAVED_PROGRAMS
            .iter()
            .any(|known| inside == Path::new(known)))
    .then(|| store.join(name))
}

fn escape_desktop_string(value: &str) -> String {
    value
        .replace('\\', "\\\\")
        .replace('\n', "\\n")
        .replace('\t', "\\t")
        .replace('\r', "\\r")
}

fn with_program(text: &str, exec: &str, outdated: impl Fn(&str) -> bool) -> Option<String> {
    let mut out = String::with_capacity(text.len() + exec.len());
    let mut in_entry = false;
    let mut changed = false;
    for line in text.split_inclusive('\n') {
        let content = line.trim_matches([' ', '\t', '\r', '\n']);
        if content.starts_with('[') {
            in_entry = content == "[Desktop Entry]";
        } else if in_entry
            && let Some((key, value)) = line.split_once('=')
            && key.trim_matches([' ', '\t']) == "Exec"
        {
            let value = value.trim_start_matches([' ', '\t']);
            let end = value.find(['\t', '\r', '\n']).unwrap_or(value.len());
            let head = value[..end].trim_end_matches(' ');
            let mut arguments = String::new();
            let program = parse_exec(head, |tail| {
                arguments = escape_desktop_string(tail);
                true
            });
            if program.is_some_and(|program| outdated(&program)) {
                out.push_str(&line[..line.len() - value.len()]);
                out.push_str(exec);
                out.push_str(&arguments);
                out.push_str(&value[head.len()..]);
                changed = true;
                continue;
            }
        }
        out.push_str(line);
    }
    changed.then_some(out)
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::fs::{PermissionsExt, symlink};

    use super::{LINUX_AUTOSTART_FILE, SavedEntry, linux_escape_exec, repair_saved_entry};
    use crate::platform::linux_login::autostart_fs::linux_set_open_at_login_in;

    #[derive(Clone, Copy, Debug)]
    enum Step {
        Check,
        TurnOn,
        TurnOff,
    }

    const STEPS: [Step; 3] = [Step::Check, Step::TurnOn, Step::TurnOff];

    #[test]
    fn every_order_of_checks_and_switches_keeps_the_last_choice() {
        let root = tempfile::tempdir().unwrap();
        let base = root.path().canonicalize().unwrap();
        let old = base.join("store/aaaa-ardia-1.0");
        let current = base.join("store/bbbb-ardia-2.0");
        let profile = base.join("profile/bin");
        let autostart = base.join("autostart");
        for folder in [&current.join("bin"), &profile, &autostart] {
            fs::create_dir_all(folder).unwrap();
            fs::set_permissions(folder, fs::Permissions::from_mode(0o755)).unwrap();
        }
        let wrapper = current.join("bin/ardia");
        fs::write(&wrapper, "#!/bin/sh\n").unwrap();
        fs::set_permissions(&wrapper, fs::Permissions::from_mode(0o755)).unwrap();
        let link = profile.join("ardia");
        symlink(&wrapper, &link).unwrap();
        let exec = |path: &std::path::Path| linux_escape_exec(path.to_str().unwrap()).unwrap();
        let moved = exec(&link);
        let saved = exec(&old.join("lib/ardia/ardia-launch"));
        let file = autostart.join(LINUX_AUTOSTART_FILE);

        for order in 0..STEPS.len().pow(4) {
            fs::write(&file, format!("[Desktop Entry]\nExec={saved}\n")).unwrap();
            let entry = SavedEntry::new();
            let (mut choice, mut checked, mut rest) = (None, false, order);
            for _ in 0..4 {
                let step = STEPS[rest % STEPS.len()];
                rest /= STEPS.len();
                match step {
                    Step::Check => {
                        entry.move_once(|| {
                            assert!(entry.0.try_lock().is_none(), "a switch must wait");
                            repair_saved_entry(&autostart, &current, profile.as_os_str());
                        });
                        checked = true;
                    }
                    Step::TurnOn | Step::TurnOff => {
                        let on = matches!(step, Step::TurnOn);
                        entry.switch(|| {
                            assert!(entry.0.try_lock().is_none(), "a move must wait");
                            assert!(linux_set_open_at_login_in(&autostart, &link, on));
                        });
                        choice = Some(on);
                    }
                }
                let program = fs::read_to_string(&file).ok().and_then(|text| {
                    text.lines()
                        .find_map(|line| line.strip_prefix("Exec="))
                        .map(str::to_owned)
                });
                let expected = match choice {
                    Some(true) => Some(&moved),
                    Some(false) => None,
                    None if checked => Some(&moved),
                    None => Some(&saved),
                };
                assert_eq!(program.as_ref(), expected, "order {order}, {step:?}");
            }
        }
    }
}
