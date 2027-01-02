use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

static ENGINES_HANDLER: AtomicUsize = AtomicUsize::new(0);
static ENGINES_HANDLER_TAKES_INFO: AtomicBool = AtomicBool::new(false);
static HUNG_UP: AtomicBool = AtomicBool::new(false);

type InfoHandler = extern "C" fn(libc::c_int, *mut libc::siginfo_t, *mut libc::c_void);
type PlainHandler = extern "C" fn(libc::c_int);

pub(crate) fn keep_saving_through_repeated_hangups() {
    let Ok(engines) = swap_handler(None) else {
        return;
    };
    let ours_already = engines.sa_sigaction == on_hangup as *const () as libc::sighandler_t;
    if ours_already || [libc::SIG_DFL, libc::SIG_IGN].contains(&engines.sa_sigaction) {
        return;
    }
    let takes_info = engines.sa_flags & libc::SA_SIGINFO != 0;
    ENGINES_HANDLER_TAKES_INFO.store(takes_info, Ordering::SeqCst);
    ENGINES_HANDLER.store(engines.sa_sigaction, Ordering::SeqCst);
    if let Err(problem) = swap_handler(Some(&ours())) {
        log::warn!("a second SIGHUP can still end Ardia before it has saved: {problem}");
    }
}

fn ours() -> libc::sigaction {
    let mut ours: libc::sigaction = unsafe { std::mem::zeroed() };
    ours.sa_sigaction = on_hangup as *const () as libc::sighandler_t;
    ours.sa_flags = libc::SA_SIGINFO | libc::SA_RESTART | libc::SA_ONSTACK;
    ours
}

fn swap_handler(new: Option<&libc::sigaction>) -> std::io::Result<libc::sigaction> {
    let new = new.map_or(std::ptr::null(), std::ptr::from_ref);
    let mut before: libc::sigaction = unsafe { std::mem::zeroed() };
    match unsafe { libc::sigaction(libc::SIGHUP, new, &mut before) } {
        0 => Ok(before),
        _ => Err(std::io::Error::last_os_error()),
    }
}

extern "C" fn on_hangup(
    signal: libc::c_int,
    info: *mut libc::siginfo_t,
    context: *mut libc::c_void,
) {
    if HUNG_UP.swap(true, Ordering::SeqCst) {
        return;
    }
    let engines = ENGINES_HANDLER.load(Ordering::SeqCst);
    unsafe {
        let errno = libc::__error();
        let kept = *errno;
        if ENGINES_HANDLER_TAKES_INFO.load(Ordering::SeqCst) {
            std::mem::transmute::<usize, InfoHandler>(engines)(signal, info, context);
        } else {
            std::mem::transmute::<usize, PlainHandler>(engines)(signal);
        }
        libc::sigaction(libc::SIGHUP, &ours(), std::ptr::null_mut());
        *errno = kept;
    }
}

#[cfg(test)]
mod tests {
    use std::process::Command;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    const SCENARIO: &str = "ARDIA_HANGUP_SCENARIO";
    const HANGUPS: &str = "ARDIA_HANGUP_COUNT";
    const STAYED: i32 = 47;

    static ENGINE_RAN: AtomicUsize = AtomicUsize::new(0);

    fn back_to_default() {
        let mut default: libc::sigaction = unsafe { std::mem::zeroed() };
        default.sa_sigaction = libc::SIG_DFL;
        unsafe { libc::sigaction(libc::SIGHUP, &default, std::ptr::null_mut()) };
    }

    extern "C" fn plain_engine(_: libc::c_int) {
        back_to_default();
        ENGINE_RAN.fetch_add(1, Ordering::SeqCst);
    }

    extern "C" fn info_engine(_: libc::c_int, _: *mut libc::siginfo_t, _: *mut libc::c_void) {
        back_to_default();
        ENGINE_RAN.fetch_add(1, Ordering::SeqCst);
    }

    fn engine_handles_hangups(handler: libc::sighandler_t, flags: libc::c_int) {
        let mut engines: libc::sigaction = unsafe { std::mem::zeroed() };
        engines.sa_sigaction = handler;
        engines.sa_flags = flags;
        swap_handler(Some(&engines)).unwrap();
    }

    #[test]
    fn a_hangup_in_a_process_of_its_own() {
        let Ok(scenario) = std::env::var(SCENARIO) else {
            return;
        };
        let hangups: usize = std::env::var(HANGUPS).unwrap().parse().unwrap();
        match scenario.as_str() {
            "plain engine" => engine_handles_hangups(plain_engine as *const () as usize, 0),
            "info engine" => {
                engine_handles_hangups(info_engine as *const () as usize, libc::SA_SIGINFO);
            }
            "ignored" => engine_handles_hangups(libc::SIG_IGN, 0),
            _ => {}
        }
        keep_saving_through_repeated_hangups();
        keep_saving_through_repeated_hangups();
        for _ in 0..hangups {
            unsafe { libc::raise(libc::SIGHUP) };
        }
        println!("ENGINE RAN {}", ENGINE_RAN.load(Ordering::SeqCst));
        std::process::exit(STAYED);
    }

    struct Ended {
        code: Option<i32>,
        signal: Option<i32>,
        said: String,
    }

    fn run(scenario: &str, hangups: usize) -> Ended {
        use std::os::unix::process::ExitStatusExt;
        let ended = Command::new(std::env::current_exe().unwrap())
            .args([
                "a_hangup_in_a_process_of_its_own",
                "--nocapture",
                "--test-threads=1",
            ])
            .env(SCENARIO, scenario)
            .env(HANGUPS, hangups.to_string())
            .output()
            .unwrap();
        Ended {
            code: ended.status.code(),
            signal: ended.status.signal(),
            said: String::from_utf8_lossy(&[ended.stdout, ended.stderr].concat()).into_owned(),
        }
    }

    #[test]
    fn every_run_of_hangups_reaches_the_engine_once_and_never_ends_the_app() {
        for scenario in ["plain engine", "info engine"] {
            for hangups in 1..=3 {
                let ended = run(scenario, hangups);
                assert_eq!(
                    ended.code,
                    Some(STAYED),
                    "{hangups} hangups ended the app ({scenario}, signal {:?}): {}",
                    ended.signal,
                    ended.said
                );
                assert!(
                    ended.said.contains("ENGINE RAN 1"),
                    "the engine didn't hear exactly one of {hangups} hangups ({scenario}): {}",
                    ended.said
                );
            }
        }
    }

    #[test]
    fn hangups_keep_their_meaning_when_the_engine_has_no_handler() {
        let ended = run("default", 1);
        assert_eq!(ended.signal, Some(libc::SIGHUP), "{}", ended.said);
        let ended = run("ignored", 2);
        assert_eq!(ended.code, Some(STAYED), "{}", ended.said);
        assert!(ended.said.contains("ENGINE RAN 0"), "{}", ended.said);
    }
}
