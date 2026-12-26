use std::ffi::{OsStr, OsString};
use std::io::{self, ErrorKind, PipeReader, Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::fs::MetadataExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

const NAME: &str = "ardia-content-rules";
const READY: [u8; 2] = [b'R', 1];
const STORED: u8 = 0;
const REFUSED: u8 = 1;
const LONGEST: u64 = 1 << 30;
const LONGEST_PROBLEM: u64 = 1 << 20;
const PIPE_ROOM: usize = 512;
const PATIENCE: Patience = Patience {
    start: Duration::from_secs(60),
    list: Duration::from_secs(300),
};

#[derive(Clone, Copy)]
struct Patience {
    start: Duration,
    list: Duration,
}

type Program = (PathBuf, u64, u64);
static PROGRAM: OnceLock<Program> = OnceLock::new();
static STORED_LISTS: AtomicUsize = AtomicUsize::new(0);

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Outcome {
    Stored(String),
    Refused(String),
    Ended,
    Unavailable(String),
}

struct Request {
    name: String,
    json: String,
    answer: Box<dyn FnOnce(Outcome) + Send>,
}

pub(super) fn stored_lists() -> usize {
    STORED_LISTS.load(Ordering::Relaxed)
}

fn identity(path: PathBuf) -> Option<Program> {
    let file = std::fs::metadata(&path).ok()?;
    Some((path, file.dev(), file.ino()))
}

pub fn enter_if_requested(end: fn(i32) -> !) {
    let mut args = std::env::args_os();
    if args.next().as_deref() != Some(OsStr::new(NAME)) {
        if let Some(program) = std::env::current_exe().ok().and_then(identity) {
            let _ = PROGRAM.set(program);
        }
        return;
    }
    let served = args
        .next()
        .and_then(|folder| super::compiling::compiler_in(Path::new(&folder)))
        .zip(until_the_end_of(io::stdin(), move || end(0)).ok())
        .is_some_and(|(compile, requests)| serve(requests, io::stdout().lock(), compile).is_ok());
    std::process::exit(if served { 0 } else { 126 });
}

fn until_the_end_of(
    mut requests: impl Read + Send + 'static,
    ended: impl FnOnce() + Send + 'static,
) -> io::Result<PipeReader> {
    let (reader, mut writer) = io::pipe()?;
    std::thread::Builder::new().spawn(move || {
        let _ = io::copy(&mut requests, &mut writer);
        ended();
    })?;
    Ok(reader)
}

struct Timed<'a, T> {
    pipe: &'a mut T,
    until: Instant,
}

impl<'a, T: AsRawFd> Timed<'a, T> {
    fn new(pipe: &'a mut T, until: Instant) -> Self {
        Self { pipe, until }
    }

    fn wait(&self, events: libc::c_short) -> io::Result<()> {
        let left = self.until.saturating_duration_since(Instant::now());
        let mut pipe = libc::pollfd {
            fd: self.pipe.as_raw_fd(),
            events,
            revents: 0,
        };
        let left = i32::try_from(left.as_millis()).unwrap_or(i32::MAX);
        match unsafe { libc::poll(&raw mut pipe, 1, left) } {
            -1 => Err(io::Error::last_os_error()),
            0 => Err(ErrorKind::TimedOut.into()),
            _ => Ok(()),
        }
    }
}

impl<T: AsRawFd + Read> Read for Timed<'_, T> {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        self.wait(libc::POLLIN)?;
        self.pipe.read(into)
    }
}

impl<T: AsRawFd + Write> Write for Timed<'_, T> {
    fn write(&mut self, from: &[u8]) -> io::Result<usize> {
        self.wait(libc::POLLOUT)?;
        self.pipe.write(&from[..from.len().min(PIPE_ROOM)])
    }

    fn flush(&mut self) -> io::Result<()> {
        self.pipe.flush()
    }
}

fn read_text(from: &mut impl Read, longest: u64) -> io::Result<Option<String>> {
    let mut size = [0; 8];
    if from.read(&mut size[..1])? == 0 {
        return Ok(None);
    }
    from.read_exact(&mut size[1..])?;
    let size = u64::from_le_bytes(size);
    if size > longest {
        return Err(ErrorKind::InvalidData.into());
    }
    let mut text = String::new();
    if from.take(size).read_to_string(&mut text)? as u64 != size {
        return Err(ErrorKind::UnexpectedEof.into());
    }
    Ok(Some(text))
}

fn write_text(to: &mut impl Write, text: &str) -> io::Result<()> {
    to.write_all(&(text.len() as u64).to_le_bytes())?;
    to.write_all(text.as_bytes())
}

fn serve(
    mut requests: impl Read,
    mut answers: impl Write,
    mut compile: impl FnMut(&str, &str) -> Result<(), String>,
) -> io::Result<()> {
    answers.write_all(&READY)?;
    answers.flush()?;
    while let Some(name) = read_text(&mut requests, LONGEST)? {
        let json = read_text(&mut requests, LONGEST)?.ok_or(ErrorKind::UnexpectedEof)?;
        match compile(&name, &json) {
            Ok(()) => answers.write_all(&[STORED])?,
            Err(problem) => {
                answers.write_all(&[REFUSED])?;
                write_text(&mut answers, &problem)?;
            }
        }
        answers.flush()?;
    }
    Ok(())
}

struct Process {
    child: Child,
    requests: Option<ChildStdin>,
    answers: ChildStdout,
    patience: Patience,
}

impl Process {
    fn start(folder: &Path) -> Option<Self> {
        let known = PROGRAM.get()?;
        if identity(known.0.clone()).as_ref() != Some(known) {
            log::warn!("[blocker] Ardia's program changed, so WebKit rules compile in the app");
            return None;
        }
        Self::run(&known.0, &[folder.into()], PATIENCE)
            .inspect_err(|problem| log::warn!("[blocker] no helper for WebKit rules: {problem}"))
            .ok()
    }

    fn run(program: &Path, args: &[OsString], patience: Patience) -> io::Result<Self> {
        let mut child = Command::new(program)
            .arg0(NAME)
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let requests = child.stdin.take();
        let answers = child.stdout.take().ok_or(ErrorKind::BrokenPipe)?;
        let mut process = Self {
            child,
            requests,
            answers,
            patience,
        };
        let mut hello = [0; READY.len()];
        Timed::new(&mut process.answers, Instant::now() + patience.start).read_exact(&mut hello)?;
        if hello == READY {
            Ok(process)
        } else {
            Err(ErrorKind::InvalidData.into())
        }
    }

    fn compile(&mut self, name: &str, json: &str) -> io::Result<Result<(), String>> {
        let until = Instant::now() + self.patience.list;
        let requests = self.requests.as_mut().ok_or(ErrorKind::BrokenPipe)?;
        let requests = &mut Timed::new(requests, until);
        let answers = &mut Timed::new(&mut self.answers, until);
        write_text(requests, name)?;
        write_text(requests, json)?;
        requests.flush()?;
        let mut kind = [0];
        answers.read_exact(&mut kind)?;
        match kind[0] {
            STORED => {
                STORED_LISTS.fetch_add(1, Ordering::Relaxed);
                Ok(Ok(()))
            }
            REFUSED => read_text(answers, LONGEST_PROBLEM)?
                .map(Err)
                .ok_or(ErrorKind::UnexpectedEof.into()),
            _ => Err(ErrorKind::InvalidData.into()),
        }
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        self.requests = None;
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn relay(requests: &Receiver<Request>, start: impl FnOnce() -> Option<Process>) {
    let mut process = start();
    let available = process.is_some();
    for Request { name, json, answer } in requests {
        let outcome = match &mut process {
            Some(running) => match running.compile(&name, &json) {
                Ok(Ok(())) => Outcome::Stored(json),
                Ok(Err(problem)) => Outcome::Refused(problem),
                Err(problem) => {
                    log::warn!("[blocker] the helper for WebKit rules ended: {problem}");
                    process = None;
                    Outcome::Ended
                }
            },
            None if available => Outcome::Ended,
            None => Outcome::Unavailable(json),
        };
        answer(outcome);
    }
}

pub(super) struct Helper(Sender<Request>);

impl Helper {
    pub(super) fn start(folder: PathBuf) -> Self {
        let (sender, requests) = channel();
        let thread = std::thread::Builder::new().name(NAME.into());
        if let Err(problem) = thread.spawn(move || relay(&requests, || Process::start(&folder))) {
            log::warn!("[blocker] no thread for WebKit rules: {problem}");
        }
        Self(sender)
    }

    pub(super) fn compile(
        &self,
        name: String,
        json: String,
        answer: impl FnOnce(Outcome) + Send + 'static,
    ) {
        let request = Request {
            name,
            json,
            answer: Box::new(answer),
        };
        if let Err(unsent) = self.0.send(request) {
            let Request { json, answer, .. } = unsent.0;
            answer(Outcome::Unavailable(json));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shell(script: &str) -> io::Result<Process> {
        shell_within(script, PATIENCE)
    }

    fn shell_within(script: &str, patience: Patience) -> io::Result<Process> {
        Process::run(
            Path::new("/bin/sh"),
            &["-c".into(), script.into()],
            patience,
        )
    }

    fn outcomes(start: impl FnOnce() -> Option<Process>, lists: &[&str]) -> Vec<Outcome> {
        let (sender, requests) = channel();
        let (seen, answers) = channel();
        for json in lists {
            let seen = seen.clone();
            Helper(sender.clone()).compile("list".into(), (*json).into(), move |outcome| {
                let _ = seen.send(outcome);
            });
        }
        drop((sender, seen));
        relay(&requests, start);
        answers.into_iter().collect()
    }

    #[test]
    fn the_helper_answers_each_list_in_order_and_stops_when_ardia_does() {
        let mut requests = Vec::new();
        for text in ["one", "[1]", "two", "[\u{e9}]", "three", ""] {
            write_text(&mut requests, text).unwrap();
        }
        let mut answers = Vec::new();
        let mut seen = Vec::new();
        serve(&requests[..], &mut answers, |name, json| {
            seen.push((name.to_owned(), json.to_owned()));
            if name == "two" {
                Err("bad rule".to_owned())
            } else {
                Ok(())
            }
        })
        .unwrap();
        let sent = [("one", "[1]"), ("two", "[\u{e9}]"), ("three", "")];
        assert_eq!(seen, sent.map(|(a, b)| (a.to_owned(), b.to_owned())));
        let mut expected = READY.to_vec();
        expected.extend([STORED, REFUSED]);
        write_text(&mut expected, "bad rule").unwrap();
        expected.push(STORED);
        assert_eq!(answers, expected);
    }

    #[test]
    fn a_request_cut_short_at_any_byte_compiles_nothing_half_read() {
        let mut whole = Vec::new();
        write_text(&mut whole, "name").unwrap();
        write_text(&mut whole, "[json]").unwrap();
        for end in 1..whole.len() {
            let ended = serve(&whole[..end], Vec::new(), |_, _| panic!("half a list"));
            assert!(ended.is_err(), "cut after {end} bytes");
        }
        assert!(serve(&whole[..0], Vec::new(), |_, _| panic!("no list")).is_ok());
        let huge = (LONGEST + 1).to_le_bytes();
        assert!(read_text(&mut &huge[..], LONGEST).is_err());
        let long_problem = (LONGEST_PROBLEM + 1).to_le_bytes();
        assert!(read_text(&mut &long_problem[..], LONGEST_PROBLEM).is_err());
    }

    #[test]
    fn without_a_helper_every_list_comes_back_to_compile_in_the_app() {
        assert_eq!(
            outcomes(|| None, &["[1]", "[2]"]),
            ["[1]", "[2]"].map(|json| Outcome::Unavailable(json.into()))
        );
        for script in ["exit 0", "printf X1", "printf R"] {
            assert!(shell(script).is_err(), "{script}");
        }
        assert!(Process::run(Path::new("/nonexistent/ardia"), &[], PATIENCE).is_err());
    }

    #[test]
    fn a_helper_that_hangs_is_given_up_and_counts_as_one_that_died() {
        let short = Duration::from_millis(200);
        let never_ready = Patience {
            start: short,
            ..PATIENCE
        };
        let hung = shell_within("exec sleep 600", never_ready).err();
        assert_eq!(hung.map(|error| error.kind()), Some(ErrorKind::TimedOut));
        let never_answers = Patience {
            list: short,
            ..PATIENCE
        };
        let hangs = || shell_within(r"printf 'R\001'; exec sleep 600", never_answers).ok();
        let long = "x".repeat(1 << 20);
        for list in ["[1]", long.as_str()] {
            assert_eq!(
                outcomes(hangs, &[list, "[2]"]),
                [Outcome::Ended, Outcome::Ended]
            );
        }
    }

    #[test]
    fn a_long_list_reaches_the_helper_whole() {
        let long = "x".repeat(1 << 20);
        let whole = 16 + "list".len() + long.len();
        let script =
            format!(r"printf 'R\001'; [ $(head -c {whole} | wc -c) = {whole} ] && printf '\000'");
        assert_eq!(
            outcomes(|| shell(&script).ok(), &[&long]),
            [Outcome::Stored(long.clone())]
        );
    }

    #[test]
    fn the_end_of_ardia_is_noticed_while_a_list_compiles() {
        let (ardia, mut requests) = io::pipe().unwrap();
        write_text(&mut requests, "list").unwrap();
        write_text(&mut requests, "[1]").unwrap();
        let (told, ended) = channel();
        let from = until_the_end_of(ardia, move || told.send(()).unwrap()).unwrap();
        let mut requests = Some(requests);
        serve(from, Vec::new(), |_, _| {
            assert!(ended.try_recv().is_err());
            requests = None;
            ended.recv().map_err(|error| error.to_string())
        })
        .unwrap();
        assert!(requests.is_none());
    }

    #[test]
    fn a_helper_that_dies_on_a_list_ends_that_list_and_the_rest() {
        let dies = || shell(r"printf 'R\001'; head -c 1 >/dev/null; exit 1").ok();
        assert_eq!(
            outcomes(dies, &["[1]", "[2]"]),
            [Outcome::Ended, Outcome::Ended]
        );
        let answers = || {
            shell(r"printf 'R\001\000\001\002\000\000\000\000\000\000\000no'; cat >/dev/null").ok()
        };
        assert_eq!(
            outcomes(answers, &["[1]", "[2]"]),
            [Outcome::Stored("[1]".into()), Outcome::Refused("no".into())]
        );
    }
}
