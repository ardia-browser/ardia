use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::Command;

pub mod cmd;
#[cfg_attr(not(test), expect(dead_code))]
#[path = "../../os_fs"]
mod os_fs {
    pub mod busy;
    pub mod version_file;
}

fn read(path: &Path, limit: usize) -> Option<Vec<u8>> {
    let mut file = os_fs::busy::once_free(|| std::fs::File::open(path), std::thread::sleep).ok()?;
    let mut bytes = vec![0; limit + 1];
    let len = file.read(&mut bytes).ok()?;
    if len > limit || file.metadata().ok()?.len() != len as u64 {
        return None;
    }
    bytes.truncate(len);
    Some(bytes)
}

fn target(exe: &Path) -> Option<PathBuf> {
    let text = String::from_utf8(read(&exe.with_extension("cmd"), 8192)?).ok()?;
    let (owner, rest) = cmd::marker_of(&text)?.split_once("/current/")?;
    if !rest.to_ascii_lowercase().ends_with(".exe") {
        return None;
    }
    let bin = exe.parent()?;
    let (root, store) = bin.ancestors().enumerate().find_map(|(depth, root)| {
        ["Programs", "ProgramsV3"].into_iter().find_map(|store| {
            let climb = format!("{}{store}\\", "..\\".repeat(depth));
            (cmd::text(owner, "current", rest, &climb)? == text).then_some((root, store))
        })
    })?;
    let plugin = root.join(store).join(owner);
    let pointer = plugin.join("current");
    let version = os_fs::version_file::read_whole(|| read(&pointer, 4096), std::thread::sleep)?;
    cmd::is_version(&version).then(|| plugin.join(version).join(rest))
}

fn main() -> io::Result<()> {
    let exe = std::env::current_exe()?;
    let program = target(&exe).ok_or_else(|| {
        io::Error::other(
            "Ardia couldn't find the linked program. Try linking it again in Settings.",
        )
    })?;
    let status = Command::new(program)
        .args(std::env::args_os().skip(1))
        .status()?;
    std::process::exit(status.code().unwrap_or(1))
}
