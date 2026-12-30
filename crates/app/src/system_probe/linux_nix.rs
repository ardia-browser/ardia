use std::ffi::{CString, OsStr};
use std::fs::Metadata;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::path::{Component, Path, PathBuf};
use std::sync::OnceLock;

use ::fs::fs_modes::is_runnable_file;
use parking_lot::Mutex;

use crate::platform::linux_login::autostart_fs::{
    LINUX_AUTOSTART_FILE, read_desktop_entry, write_autostart_file,
};
use crate::platform::linux_login::{linux_escape_exec, parse_exec};

const SAVED_PROGRAMS: [&str; 3] = ["bin/ardia", "lib/ardia/ardia", "lib/ardia/ardia-launch"];
const MAX_NESTED_LINKS: u8 = 40;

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
        return SEEN
            .get()
            .filter(|link| is_runnable_file(link) && no_other_account_can_repoint(link))
            .cloned();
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
                && no_other_account_can_repoint(link)
        })
}

fn no_other_account_can_repoint(link: &Path) -> bool {
    link.parent()
        .and_then(|folder| folder.canonicalize().ok())
        .is_some_and(|folder| {
            std::fs::metadata(&folder).is_ok_and(|meta| !another_account_can_write(&folder, &meta))
        })
        && follow_as_this_account(PathBuf::new(), link, MAX_NESTED_LINKS).is_some()
}

fn follow_as_this_account(mut at: PathBuf, path: &Path, links: u8) -> Option<PathBuf> {
    let me = unsafe { libc::geteuid() };
    for part in path.components() {
        if part == Component::ParentDir {
            at.pop();
            continue;
        }
        at.push(part);
        let meta = std::fs::symlink_metadata(&at).ok()?;
        if meta.uid() != 0 && meta.uid() != me {
            return None;
        }
        if meta.is_symlink() {
            let target = std::fs::read_link(&at).ok()?;
            at.pop();
            at = follow_as_this_account(at, &target, links.checked_sub(1)?)?;
        } else if !(meta.is_dir() && meta.mode() & 0o1000 != 0)
            && another_account_can_write(&at, &meta)
        {
            return None;
        }
    }
    Some(at)
}

fn another_account_can_write(at: &Path, meta: &Metadata) -> bool {
    let open = meta.mode() & 0o002 != 0
        || meta.mode() & 0o020 != 0 && (has_access_list(at) || !is_private_group(meta.gid()));
    open && !out_of_reach(at)
}

fn out_of_reach(at: &Path) -> bool {
    at.ancestors()
        .skip(1)
        .any(|above| std::fs::symlink_metadata(above).is_ok_and(|meta| meta.mode() & 0o077 == 0))
}

fn has_access_list(at: &Path) -> bool {
    let Ok(at) = CString::new(at.as_os_str().as_bytes()) else {
        return true;
    };
    let name = c"system.posix_acl_access";
    unsafe { libc::getxattr(at.as_ptr(), name.as_ptr(), std::ptr::null_mut(), 0) >= 0 }
}

fn is_private_group(gid: u32) -> bool {
    let (Ok(sources), Ok(users), Ok(groups)) = (
        std::fs::read_to_string("/etc/nsswitch.conf"),
        std::fs::read_to_string("/etc/passwd"),
        std::fs::read_to_string("/etc/group"),
    ) else {
        return false;
    };
    local_accounts_only(&sources) && only_member(gid, unsafe { libc::geteuid() }, &users, &groups)
}

fn local_accounts_only(switch: &str) -> bool {
    let rows: Vec<(&str, &str)> = switch
        .lines()
        .filter_map(|line| {
            line.split('#')
                .next()?
                .trim_start()
                .split_once([':', ' ', '\t'])
        })
        .collect();
    ["passwd", "group"]
        .iter()
        .all(|database| rows.iter().any(|(name, _)| name == database))
        && rows
            .iter()
            .filter(|(name, _)| matches!(*name, "passwd" | "group" | "initgroups"))
            .all(|(_, sources)| {
                sources
                    .split(['[', ']'])
                    .step_by(2)
                    .flat_map(str::split_whitespace)
                    .all(|source| matches!(source, "files" | "systemd"))
            })
}

fn only_member(gid: u32, me: u32, users: &str, groups: &str) -> bool {
    let rows = |text: &str| -> Vec<Vec<String>> {
        text.lines()
            .map(|line| line.split(':').map(str::to_owned).collect())
            .collect()
    };
    let id = |row: &[String], at: usize| row.get(at).and_then(|field| field.parse::<u32>().ok());
    let users = rows(users);
    let Some(name) = users
        .iter()
        .find(|row| id(row, 2) == Some(me))
        .map(|row| &row[0])
    else {
        return false;
    };
    let mut groups = rows(groups);
    groups.retain(|row| id(row, 2) == Some(gid));
    !groups.is_empty()
        && groups.iter().all(|row| {
            row[0] == *name
                && row.get(3).is_none_or(|members| {
                    members
                        .split(',')
                        .all(|member| member.is_empty() || member == name)
                })
        })
        && users
            .iter()
            .all(|row| id(row, 3) != Some(gid) || row[0] == *name)
}

pub(super) fn repair_saved_entry(autostart: &Path, package: &Path, path: &OsStr) {
    let file = autostart.join(LINUX_AUTOSTART_FILE);
    let Some(saved) = std::fs::symlink_metadata(&file)
        .ok()
        .filter(|meta| meta.is_file())
    else {
        return;
    };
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
        && write_autostart_file(autostart, &repaired, Some(saved.permissions()))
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
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::fs::{PermissionsExt, symlink};

    use super::{
        LINUX_AUTOSTART_FILE, SavedEntry, is_private_group, linux_escape_exec, local_accounts_only,
        no_other_account_can_repoint, only_member, repair_saved_entry,
    };
    use crate::platform::linux_login::autostart_fs::linux_set_open_at_login_in;

    fn mode(path: &std::path::Path, mode: u32) {
        fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
    }

    #[test]
    fn a_group_is_private_only_when_this_account_is_its_one_member() {
        let users = "root:x:0:0::/root:/bin/sh\nana:x:1000:1000::/home/ana:/bin/sh\n";
        for (groups, others, private) in [
            ("ana:x:1000:\n", "", true),
            ("ana:x:1000:ana\n", "", true),
            ("ana:x:1000:bob\n", "", false),
            ("ana:x:1000:\nshared:x:1000:\n", "", false),
            ("users:x:1000:\n", "", false),
            ("ana:x:100:\n", "", false),
            (
                "ana:x:1000:\n",
                "bob:x:1001:1000::/home/bob:/bin/sh\n",
                false,
            ),
        ] {
            let users = format!("{users}{others}");
            assert_eq!(only_member(1000, 1000, &users, groups), private, "{groups}");
        }
        assert!(!only_member(1000, 1001, users, "ana:x:1000:\n"));
    }

    #[test]
    fn a_group_is_never_private_where_a_directory_service_can_add_accounts() {
        for (switch, local) in [
            (
                "passwd: files systemd\ngroup: files [SUCCESS=merge] systemd\n",
                true,
            ),
            (
                "passwd:\tfiles # sss\ngroup: files\nhosts: files dns\n",
                true,
            ),
            ("passwd: files sss systemd\ngroup: files systemd\n", false),
            ("passwd: files\ngroup: files [SUCCESS=merge] ldap\n", false),
            ("passwd: compat\ngroup: compat\n", false),
            ("passwd: files\n", false),
            ("passwd: files\ngroup: files\ninitgroups: files\n", true),
            (
                "passwd: files\ngroup: files\ninitgroups: files sss\n",
                false,
            ),
            ("passwd: files\ngroup: files\ngroup: files sss\n", false),
        ] {
            assert_eq!(local_accounts_only(switch), local, "{switch}");
        }
    }

    #[test]
    fn a_group_writable_folder_counts_only_for_a_shared_group_or_an_access_list() {
        let root = tempfile::tempdir().unwrap();
        let base = root.path().canonicalize().unwrap();
        let folder = base.join("bin");
        fs::create_dir(&folder).unwrap();
        let program = base.join("program");
        fs::write(&program, "").unwrap();
        mode(&base, 0o755);
        mode(&program, 0o755);
        let link = folder.join("ardia");
        symlink(&program, &link).unwrap();
        let private = is_private_group(unsafe { libc::getegid() });
        for (above, bits, accepted) in [
            (0o755, 0o755, true),
            (0o755, 0o775, private),
            (0o755, 0o757, false),
            (0o710, 0o757, false),
            (0o700, 0o757, true),
            (0o700, 0o777, true),
        ] {
            mode(&base, above);
            mode(&folder, bits);
            assert_eq!(
                no_other_account_can_repoint(&link),
                accepted,
                "{above:o} {bits:o}"
            );
        }

        let open = tempfile::tempdir().unwrap();
        let open = open.path().canonicalize().unwrap();
        mode(&open, 0o757);
        symlink(&program, open.join("ardia")).unwrap();
        symlink(&open, base.join("elsewhere")).unwrap();
        assert!(!no_other_account_can_repoint(&base.join("elsewhere/ardia")));
        mode(&base, 0o755);
        mode(&folder, 0o757);

        let mut list = 2u32.to_le_bytes().to_vec();
        for (tag, access, id) in [
            (0x01u16, 7u16, u32::MAX),
            (0x02, 7, 65534),
            (0x04, 5, u32::MAX),
            (0x10, 7, u32::MAX),
            (0x20, 5, u32::MAX),
        ] {
            list.extend(tag.to_le_bytes());
            list.extend(access.to_le_bytes());
            list.extend(id.to_le_bytes());
        }
        let name = std::ffi::CString::new(folder.as_os_str().as_bytes()).unwrap();
        let set = unsafe {
            libc::setxattr(
                name.as_ptr(),
                c"system.posix_acl_access".as_ptr(),
                list.as_ptr().cast(),
                list.len(),
                0,
            )
        };
        assert_eq!(set, 0, "{}", std::io::Error::last_os_error());
        assert!(!no_other_account_can_repoint(&link));
    }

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
            for part in folder
                .ancestors()
                .take_while(|part| part.starts_with(&base))
            {
                mode(part, 0o755);
            }
        }
        let wrapper = current.join("bin/ardia");
        fs::write(&wrapper, "#!/bin/sh\n").unwrap();
        mode(&wrapper, 0o755);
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
