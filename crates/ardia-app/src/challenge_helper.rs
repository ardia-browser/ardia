#[cfg(unix)]
use std::io::{BufRead, BufReader, Write};
#[cfg(unix)]
use std::os::unix::net::UnixStream;
#[cfg(unix)]
use std::path::{Path, PathBuf};
#[cfg(unix)]
use std::process::{Child, Command, Stdio};
#[cfg(unix)]
use std::time::{Duration, Instant};

use serde_json::Value;
#[cfg(unix)]
use serde_json::json;

#[cfg(unix)]
use crate::control_scope::PerScope;
use crate::coordinator::AppCoordinator;

#[cfg(unix)]
pub const VERSION: u64 = 1;
#[cfg(unix)]
pub const IDLE: Duration = Duration::from_secs(600);
#[cfg(unix)]
const START_WAIT: Duration = Duration::from_secs(30);

#[cfg(unix)]
struct Running {
    child: Child,
    socket: PathBuf,
    program: PathBuf,
    last: Instant,
    version: u64,
}

#[cfg(unix)]
static BOOK: PerScope<Option<Running>> = PerScope::new();

#[cfg(unix)]
fn program() -> Option<PathBuf> {
    if let Some(env) = std::env::var("ARDIA_CHALLENGE_HELPER")
        .ok()
        .filter(|path| !path.is_empty())
    {
        return Some(PathBuf::from(env));
    }
    let bundled = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_owned))
        .and_then(|folder| {
            folder
                .parent()
                .map(|contents| contents.join("Helpers/ard-challenge-helper"))
        });
    bundled.filter(|path| path.is_file())
}

#[cfg(unix)]
fn socket_path(c: &AppCoordinator) -> PathBuf {
    let dir = c.config.data_dir.clone().unwrap_or_else(std::env::temp_dir);
    dir.join("challenge-helper.sock")
}

#[cfg(unix)]
fn reachable(socket: &Path) -> bool {
    UnixStream::connect(socket).is_ok()
}

#[cfg(unix)]
fn stop(running: &mut Running) {
    let _ = running.child.kill();
    let _ = running.child.wait();
    let _ = std::fs::remove_file(&running.socket);
}

#[cfg(unix)]
fn spawn(c: &AppCoordinator, program: &Path) -> Result<Running, String> {
    let socket = socket_path(c);
    let _ = std::fs::remove_file(&socket);
    let mut command = Command::new(program);
    command.arg("--socket").arg(&socket);
    let model = c
        .config
        .data_dir
        .clone()
        .unwrap_or_else(std::env::temp_dir)
        .join("models")
        .join(crate::challenge_model::ID);
    if model.is_dir() {
        command.arg("--model").arg(&model);
    }
    let child = command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|problem| format!("the local helper did not start: {problem}"))?;
    let started = Instant::now();
    let mut handshake = None;
    while started.elapsed() < START_WAIT {
        if let Ok(mut stream) = UnixStream::connect(&socket) {
            stream.set_read_timeout(Some(Duration::from_secs(5))).ok();
            let line = json!({ "version": VERSION }).to_string() + "\n";
            if stream.write_all(line.as_bytes()).is_ok() {
                let mut reply = String::new();
                if BufReader::new(stream).read_line(&mut reply).is_ok() {
                    handshake = serde_json::from_str::<Value>(reply.trim()).ok();
                    break;
                }
            }
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    let Some(answer) = handshake else {
        let mut child = child;
        let _ = child.kill();
        return Err("the local helper did not answer its handshake".to_owned());
    };
    if answer.get("ok") != Some(&Value::Bool(true)) {
        let mut child = child;
        let _ = child.kill();
        return Err(format!("the local helper refused its version: {answer}"));
    }
    Ok(Running {
        child,
        socket,
        program: program.to_owned(),
        last: Instant::now(),
        version: answer
            .get("version")
            .and_then(Value::as_u64)
            .unwrap_or(VERSION),
    })
}

#[cfg(unix)]
fn ensure(c: &AppCoordinator) -> Result<PathBuf, String> {
    let Some(program) = program() else {
        return Err("no local challenge helper is installed".to_owned());
    };
    BOOK.with(|book| {
        if let Some(running) = book.as_mut() {
            let idle = running.last.elapsed();
            if running.version == VERSION
                && running.program == program
                && idle < IDLE
                && reachable(&running.socket)
            {
                running.last = Instant::now();
                return Ok(running.socket.clone());
            }
            stop(running);
        }
        let running = spawn(c, &program)?;
        let socket = running.socket.clone();
        *book = Some(running);
        Ok(socket)
    })
}

#[cfg(unix)]
fn once(socket: &Path, request: &Value) -> Result<Value, String> {
    let mut stream = UnixStream::connect(socket)
        .map_err(|problem| format!("the local helper is unreachable: {problem}"))?;
    stream.set_read_timeout(Some(Duration::from_secs(15))).ok();
    let line = request.to_string() + "\n";
    stream
        .write_all(line.as_bytes())
        .map_err(|problem| problem.to_string())?;
    let mut reply = String::new();
    BufReader::new(stream)
        .read_line(&mut reply)
        .map_err(|problem| problem.to_string())?;
    serde_json::from_str(reply.trim())
        .map_err(|problem| format!("the local helper answered badly: {problem}"))
}

#[cfg(unix)]
pub fn ask(c: &AppCoordinator, request: Value) -> Result<Value, String> {
    let socket = ensure(c)?;
    match once(&socket, &request) {
        Ok(answer) => {
            BOOK.with(|book| {
                if let Some(running) = book.as_mut()
                    && running.socket == socket
                {
                    running.last = Instant::now();
                }
            });
            Ok(answer)
        }
        Err(first) => {
            BOOK.with(|book| {
                if let Some(running) = book.as_mut()
                    && running.socket == socket
                {
                    stop(running);
                }
            });
            let socket = ensure(c)?;
            once(&socket, &request).map_err(|second| format!("{first}; retry: {second}"))
        }
    }
}

#[cfg(not(unix))]
pub fn ask(_c: &AppCoordinator, _request: Value) -> Result<Value, String> {
    Err("no local challenge helper is installed".to_owned())
}
