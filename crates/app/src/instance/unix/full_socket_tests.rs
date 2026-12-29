use crate::cli::{CliOutcome, LaunchConfig};
use crate::control_doorbell::{Outcome, refusal_line};
use crate::coordinator::AppCoordinator;
use crate::instance::take_queued;
use crate::ipc::socket::tests::private_folder;
use crate::ipc::socket::{ControlServer, MAX_CONNECTIONS};
use crate::launch_open::LaunchWindow;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

const LINK: &str = "https://handed.example/";

struct FullArdia {
    app: Arc<AppCoordinator>,
    config: Box<LaunchConfig>,
    queue: PathBuf,
    held: Vec<UnixStream>,
    _server: ControlServer,
    _dir: tempfile::TempDir,
    _scope: crate::control_scope::Entered,
}

impl FullArdia {
    fn new(switches: &[&str]) -> Self {
        let scope = crate::control_scope::ControlScope::isolated();
        let dir = crate::test_folders::tempdir().expect("dir");
        let data = private_folder(&dir, "data");
        let store = Arc::new(state::BrowserStore::in_memory(
            state::BrowserState::from_session(
                state::persistence::session::SessionData::fresh(Default::default()),
                1_795_000_000_000,
            ),
            state::ids::IdGen::with_launch("full-socket"),
        ));
        let engine: Arc<dyn engine::BrowserEngine> =
            Arc::new(engine::MockBrowserEngine::started());
        let app = AppCoordinator::new(
            store,
            engine,
            crate::CoordinatorConfig {
                data_dir: Some(data.clone()),
                ..Default::default()
            },
        );
        app.set_waker(|| {});
        app.start();
        app.pump();

        let mut args = vec!["ardia".into(), "--data-dir".into(), data.into_os_string()];
        args.extend(switches.iter().map(Into::into));
        args.push(LINK.into());
        let CliOutcome::Run(config) = crate::cli::parse(args, &|_| None) else {
            panic!("launch arguments");
        };

        let socket = config.socket_path();
        let server = ControlServer::start(socket.clone(), &app).expect("a server");
        let held = (0..MAX_CONNECTIONS)
            .map(|_| UnixStream::connect(&socket).expect("a slot"))
            .collect();
        let mut refusal = String::new();
        BufReader::new(UnixStream::connect(&socket).expect("one too many"))
            .read_line(&mut refusal)
            .expect("a refusal");
        assert!(refusal.contains("Too many programs"), "{refusal}");

        Self {
            queue: dir.path().join("queue"),
            app,
            config,
            held,
            _server: server,
            _dir: dir,
            _scope: scope,
        }
    }

    fn free_a_slot_once_the_launch_is_turned_away(&mut self) {
        let socket = self.config.socket_path();
        let server = socket.with_extension("server");
        std::fs::rename(&socket, &server).expect("the server moved aside");
        let full = UnixListener::bind(&socket).expect("a full socket");
        let slot = self.held.pop();
        std::thread::spawn(move || {
            let (mut launch, _) = full.accept().expect("the launch");
            std::fs::rename(&server, &socket).expect("the server back");
            drop(slot);
            writeln!(launch, "{}", refusal_line(Outcome::Full)).expect("turned away");
        });
    }

    fn launch<T: Send>(
        &mut self,
        launch: impl FnOnce(&mut LaunchConfig, &std::path::Path) -> T + Send,
    ) -> T {
        let Self {
            app, config, queue, ..
        } = self;
        let started = Instant::now();
        std::thread::scope(|threads| {
            let launching = threads.spawn(|| launch(config, queue));
            while !launching.is_finished() {
                assert!(started.elapsed() < Duration::from_secs(60), "stuck");
                app.pump();
                std::thread::sleep(Duration::from_millis(5));
            }
            app.pump();
            launching.join().expect("the launch")
        })
    }

    fn opened(&self) -> usize {
        self.app
            .store()
            .snapshot()
            .tabs
            .values()
            .filter(|tab| tab.url.as_str() == LINK)
            .count()
    }
}

#[test]
fn a_window_launch_opens_once_a_full_ardia_frees_a_slot() {
    for (switch, window) in [
        ("--new-window", LaunchWindow::New),
        ("--incognito", LaunchWindow::Private),
    ] {
        let mut ardia = FullArdia::new(&[switch]);
        let before = ardia.app.store().snapshot().windows.len();
        ardia.free_a_slot_once_the_launch_is_turned_away();
        let code = ardia.launch(|config, queue| {
            super::window(
                config,
                window,
                Duration::from_secs(15),
                Some(queue),
                "Ardia",
            )
        });
        assert_eq!(code, Ok(0), "{switch}");
        assert_eq!(ardia.app.store().snapshot().windows.len(), before + 1);
        assert_eq!(ardia.opened(), 1, "{switch}");
    }
}

#[test]
fn a_queued_link_a_full_ardia_turns_away_is_not_kept() {
    let mut ardia = FullArdia::new(&[]);
    let code = ardia.launch(|config, queue| super::leave_for_later(config, Some(queue), "Ardia"));
    assert_eq!(code, Some(1));
    assert!(
        take_queued(&ardia.queue).is_empty(),
        "a link the launch gave up on must not open later"
    );
}

#[test]
fn a_queued_link_the_running_ardia_already_took_counts_as_delivered() {
    let mut ardia = FullArdia::new(&[]);
    let socket = ardia.config.socket_path();
    std::fs::rename(&socket, socket.with_extension("server")).expect("the server moved aside");
    let full = UnixListener::bind(&socket).expect("a full socket");
    let queue = ardia.queue.clone();
    std::thread::spawn(move || {
        let _probe = full.accept().expect("the probe");
        let (mut launch, _) = full.accept().expect("the launch");
        assert_eq!(take_queued(&queue), [LINK]);
        writeln!(launch, "{}", refusal_line(Outcome::Full)).expect("turned away");
    });
    let code = ardia.launch(|config, queue| super::leave_for_later(config, Some(queue), "Ardia"));
    assert_eq!(code, Some(0));
}

#[test]
fn a_window_launch_to_an_ardia_that_stays_full_says_so() {
    let mut ardia = FullArdia::new(&["--new-window"]);
    let message = ardia
        .launch(|config, queue| {
            super::window(
                config,
                LaunchWindow::New,
                Duration::from_millis(500),
                Some(queue),
                "Ardia",
            )
        })
        .expect_err("no slot");
    assert!(
        message.contains("every control connection is in use"),
        "{message}"
    );
    assert!(take_queued(&ardia.queue).is_empty());
}
