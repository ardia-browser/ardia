use block2::RcBlock;
use dispatch2::{_dispatch_source_type_signal, DispatchObject, DispatchQueue, DispatchSource};
use objc2_app_kit::NSApplication;

pub(crate) fn quit_on_every_hangup() {
    let terminate = || {
        if let Some(main) = objc2::MainThreadMarker::new() {
            log::info!("quitting, because a hangup asked to");
            NSApplication::sharedApplication(main).terminate(None);
        }
    };
    take_hangups(DispatchQueue::main(), terminate);
}

fn take_hangups(queue: &DispatchQueue, hung_up: impl Fn() + Send + 'static) {
    let carried = crate::counted::carried();
    let event = RcBlock::new(move || {
        let _counting = carried.enter();
        hung_up();
    });
    let carried = crate::counted::carried();
    let registered = RcBlock::new(move || {
        let _counting = carried.enter();
        let mut ours: libc::sigaction = unsafe { std::mem::zeroed() };
        ours.sa_sigaction = left_to_the_source as *const () as libc::sighandler_t;
        ours.sa_flags = libc::SA_RESTART | libc::SA_ONSTACK;
        if unsafe { libc::sigaction(libc::SIGHUP, &ours, std::ptr::null_mut()) } != 0 {
            let problem = std::io::Error::last_os_error();
            log::warn!("a second SIGHUP can still end Ardia before it has saved: {problem}");
        }
    });
    unsafe {
        let source = DispatchSource::new(
            (&raw const _dispatch_source_type_signal).cast_mut(),
            libc::SIGHUP as usize,
            0,
            Some(queue),
        );
        source.set_event_handler_with_block(RcBlock::as_ptr(&event));
        source.set_registration_handler_with_block(RcBlock::as_ptr(&registered));
        source.activate();
        std::mem::forget(source);
    }
}

extern "C" fn left_to_the_source(_: libc::c_int) {}

#[cfg(test)]
#[path = "order_tests.rs"]
mod order_tests;

#[cfg(test)]
mod tests {
    use std::os::unix::process::ExitStatusExt;
    use std::process::Command;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::mpsc::{Receiver, channel};
    use std::time::{Duration, Instant};

    use super::*;

    const SCENARIO: &str = "ARDIA_HANGUP_SCENARIO";
    const STAYED: i32 = 47;
    const GIVE_UP: Duration = Duration::from_secs(60);

    static ENGINE_RAN: AtomicUsize = AtomicUsize::new(0);

    extern "C" fn one_shot_engine(signal: libc::c_int) {
        ENGINE_RAN.fetch_add(1, Ordering::SeqCst);
        unsafe { libc::signal(signal, libc::SIG_DFL) };
    }

    fn hang_up() {
        assert_eq!(unsafe { libc::kill(libc::getpid(), libc::SIGHUP) }, 0);
    }

    fn handler() -> libc::sighandler_t {
        let mut now: libc::sigaction = unsafe { std::mem::zeroed() };
        unsafe { libc::sigaction(libc::SIGHUP, std::ptr::null(), &mut now) };
        now.sa_sigaction
    }

    fn take_over() -> Receiver<()> {
        let queue = DispatchQueue::new("ardia.test.hangups", None);
        let (heard, hangups) = channel();
        take_hangups(&queue, move || heard.send(()).unwrap());
        let give_up = Instant::now() + GIVE_UP;
        while handler() != left_to_the_source as *const () as libc::sighandler_t {
            assert!(Instant::now() < give_up, "Chromium still takes hangups");
            std::thread::yield_now();
        }
        hangups
    }

    #[test]
    fn hangups_in_a_process_of_their_own() {
        let Ok(scenario) = std::env::var(SCENARIO) else {
            return;
        };
        unsafe { libc::signal(libc::SIGHUP, one_shot_engine as *const () as usize) };
        if scenario == "after the engine's one shot" {
            hang_up();
            while handler() != libc::SIG_DFL {
                std::thread::yield_now();
            }
        }
        let hangups = take_over();
        let engine_ran = ENGINE_RAN.load(Ordering::SeqCst);
        match scenario.as_str() {
            "at once" => {
                std::thread::scope(|scope| {
                    for _ in 0..8 {
                        scope.spawn(|| (0..50).for_each(|_| hang_up()));
                    }
                });
                hangups.recv_timeout(GIVE_UP).unwrap();
            }
            "a child" => {
                let ended = Command::new("/bin/sh")
                    .args(["-c", "kill -HUP $$"])
                    .status();
                assert_eq!(ended.unwrap().signal(), Some(libc::SIGHUP));
            }
            _ => {
                for _ in 0..3 {
                    hang_up();
                    hangups.recv_timeout(GIVE_UP).unwrap();
                }
            }
        }
        assert_eq!(
            ENGINE_RAN.load(Ordering::SeqCst),
            engine_ran,
            "its handler ends the app on the next hangup while it runs"
        );
        std::process::exit(STAYED);
    }

    fn stays(scenario: &str) {
        let ended = Command::new(std::env::current_exe().unwrap())
            .args(["hangups_in_a_process_of_their_own", "--nocapture"])
            .env(SCENARIO, scenario)
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&[ended.stdout, ended.stderr].concat()).into_owned();
        assert_eq!(
            ended.status.code(),
            Some(STAYED),
            "{scenario}: signal {:?}: {said}",
            ended.status.signal()
        );
    }

    #[test]
    fn every_hangup_asks_to_quit_and_none_ends_the_app() {
        for scenario in ["one by one", "at once", "after the engine's one shot"] {
            stays(scenario);
        }
    }

    #[test]
    fn a_program_ardia_starts_still_ends_on_a_hangup() {
        stays("a child");
    }
}
