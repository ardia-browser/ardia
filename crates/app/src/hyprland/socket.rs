use std::ffi::OsStr;
use std::io::{BufRead, BufReader, Error, ErrorKind, Read, Write as _};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::time::{Duration, Instant};

use socket2::{Domain, SockAddr, Socket, Type};

const IPC_TIMEOUT: Duration = Duration::from_secs(1);
const ANSWER_LIMIT: usize = 4096;
const RELOAD: &[u8] = b"configreloaded>>\n";

fn connect(signature: &OsStr, socket: &str) -> std::io::Result<UnixStream> {
    let runtime = std::env::var_os("XDG_RUNTIME_DIR")
        .filter(|dir| Path::new(dir).is_absolute())
        .ok_or_else(|| Error::new(ErrorKind::NotFound, "missing absolute XDG_RUNTIME_DIR"))?;
    open(
        &Path::new(&runtime)
            .join("hypr")
            .join(signature)
            .join(socket),
    )
}

fn open(path: &Path) -> std::io::Result<UnixStream> {
    let socket = Socket::new(Domain::UNIX, Type::STREAM, None)?;
    socket.connect_timeout(&SockAddr::unix(path)?, IPC_TIMEOUT)?;
    Ok(std::os::fd::OwnedFd::from(socket).into())
}

pub(super) fn ask(signature: &OsStr, request: &str) -> std::io::Result<bool> {
    let mut socket = connect(signature, ".socket.sock")?;
    socket.set_write_timeout(Some(IPC_TIMEOUT))?;
    socket.write_all(request.as_bytes())?;
    read_answer(&socket, Instant::now)
}

fn read_answer(mut socket: &UnixStream, mut now: impl FnMut() -> Instant) -> std::io::Result<bool> {
    let deadline = now() + IPC_TIMEOUT;
    let mut answer = [0; ANSWER_LIMIT + 1];
    let mut used = 0;
    while used <= ANSWER_LIMIT {
        let remaining = deadline
            .checked_duration_since(now())
            .filter(|remaining| !remaining.is_zero())
            .ok_or(ErrorKind::TimedOut)?;
        socket.set_read_timeout(Some(remaining))?;
        let read = socket.read(&mut answer[used..])?;
        if read == 0 {
            return Ok(answer[..used].trim_ascii() == b"ok");
        }
        used += read;
    }
    Ok(false)
}

fn watch(mut events: impl BufRead, mut reloaded: impl FnMut()) -> std::io::Result<()> {
    let mut event = Vec::with_capacity(RELOAD.len());
    loop {
        event.clear();
        let read = events
            .by_ref()
            .take(RELOAD.len() as u64)
            .read_until(b'\n', &mut event)?;
        if read == 0 {
            return Ok(());
        }
        if event == RELOAD {
            reloaded();
        } else if !event.ends_with(b"\n") {
            events.skip_until(b'\n')?;
        }
    }
}

pub(super) fn on_config_reload(signature: &OsStr, reloaded: fn(&OsStr)) -> std::io::Result<()> {
    let events = BufReader::new(connect(signature, ".socket2.sock")?);
    let signature = signature.to_owned();
    crate::counted::thread_under(
        "ardia-hyprland-reload",
        crate::counted::token(),
        move || {
            let _ = watch(events, || reloaded(&signature));
        },
    )
}

#[cfg(test)]
#[path = "socket_tests.rs"]
mod tests;
