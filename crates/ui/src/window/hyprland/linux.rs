use std::ffi::OsStr;
use std::io::{BufRead as _, BufReader, Error, ErrorKind, Read as _, Write as _};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::time::Duration;

const IPC_TIMEOUT: Duration = Duration::from_secs(1);
const ANSWER_LIMIT: u64 = 4096;

fn connect(signature: &OsStr, socket: &str) -> std::io::Result<UnixStream> {
    let runtime = std::env::var_os("XDG_RUNTIME_DIR")
        .ok_or_else(|| Error::new(ErrorKind::NotFound, "XDG_RUNTIME_DIR isn't set"))?;
    UnixStream::connect(
        PathBuf::from(runtime)
            .join("hypr")
            .join(signature)
            .join(socket),
    )
}

pub(super) fn ask(signature: &OsStr, request: &str) -> std::io::Result<String> {
    let mut socket = connect(signature, ".socket.sock")?;
    socket.set_read_timeout(Some(IPC_TIMEOUT))?;
    socket.set_write_timeout(Some(IPC_TIMEOUT))?;
    socket.write_all(request.as_bytes())?;
    let mut answer = String::new();
    socket.take(ANSWER_LIMIT).read_to_string(&mut answer)?;
    Ok(answer)
}

pub(super) fn on_config_reload(signature: &OsStr, reloaded: fn(&OsStr)) -> std::io::Result<()> {
    let events = BufReader::new(connect(signature, ".socket2.sock")?);
    let signature = signature.to_owned();
    std::thread::Builder::new()
        .name("ardia-hyprland-reload".into())
        .spawn(move || {
            for event in events.split(b'\n').map_while(Result::ok) {
                if event.starts_with(b"configreloaded>>") {
                    reloaded(&signature);
                }
            }
        })?;
    Ok(())
}
