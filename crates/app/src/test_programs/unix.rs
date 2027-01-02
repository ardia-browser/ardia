use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

const IMAGE: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/unix-test-program"));

pub(crate) fn write_in_a_child(script: &str, path: &Path, input: &[u8]) {
    let mut child = Command::new("sh")
        .args(["-c", script, "sh"])
        .arg(path)
        .stdin(Stdio::piped())
        .spawn()
        .expect("sh");
    let mut stdin = child.stdin.take().expect("its input");
    stdin.write_all(input).expect("write");
    drop(stdin);
    assert!(child.wait().expect("wait").success(), "{script}");
}

pub(crate) fn install_as(folder: &Path, name: &str) -> PathBuf {
    std::fs::create_dir_all(folder).expect("folder");
    let path = folder.join(name);
    write_in_a_child(r#"cat > "$1" && chmod 755 "$1""#, &path, IMAGE);
    std::fs::canonicalize(path).expect("canonical")
}

pub(crate) fn spawn_waiting(path: &Path) -> Child {
    crate::spawn::spawn(Command::new(path).stdin(Stdio::piped())).expect("spawn")
}
