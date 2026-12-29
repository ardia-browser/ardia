use crate::cli::{CliOutcome, LaunchConfig};
use crate::coordinator::AppCoordinator;
use crate::instance::{hand_off_with, take_queued};
use crate::ipc::socket::tests::private_folder;
use crate::ipc::socket::{ControlServer, MAX_CONNECTIONS};
use crate::launch_open::LaunchWindow;
use std::io::{BufRead, BufReader};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

const LINK: &str = "https://handed.example/";
const FREED_AFTER: Duration = Duration::from_millis(300);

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

    fn launch<T: Send>(
        &mut self,
        free_a_slot: bool,
        launch: impl FnOnce(&mut LaunchConfig, &std::path::Path) -> T + Send,
    ) -> T {
        let Self {
            app,
            config,
            queue,
            held,
            ..
        } = self;
        let started = Instant::now();
        std::thread::scope(|threads| {
            let launching = threads.spawn(|| launch(config, queue));
            while !launching.is_finished() {
                assert!(started.elapsed() < Duration::from_secs(60), "stuck");
                if free_a_slot && started.elapsed() >= FREED_AFTER && held.len() == MAX_CONNECTIONS
                {
                    held.pop();
                }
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
fn a_second_launch_opens_its_link_once_a_full_ardia_frees_a_slot() {
    let mut ardia = FullArdia::new(&[]);
    let code = ardia.launch(true, |config, queue| {
        hand_off_with(config, None, Duration::from_secs(15), Some(queue))
    });
    assert_eq!(code, 0, "a slot freed mid-wait, so the link must open");
    assert_eq!(ardia.opened(), 1);
    assert!(take_queued(&ardia.queue).is_empty());
}

#[test]
fn a_hand_off_to_an_ardia_that_stays_full_says_so_at_its_deadline() {
    let mut ardia = FullArdia::new(&[]);
    let wait = Duration::from_millis(500);
    let started = Instant::now();
    let refused = ardia.launch(false, |config, _| {
        crate::instance::forward(&config.socket_path(), &config.open_urls, wait)
    });
    assert_eq!(
        refused.map_err(|problem| problem.to_string()),
        Err("every control connection is in use".to_owned())
    );
    assert!(started.elapsed() >= wait - Duration::from_millis(100));
    let code = ardia.launch(false, |config, queue| {
        hand_off_with(config, None, wait, Some(queue))
    });
    assert_eq!(code, 1);
    assert_eq!(ardia.opened(), 0);
    assert!(
        take_queued(&ardia.queue).is_empty(),
        "a link the launch gave up on must not open later"
    );
}

#[test]
fn a_window_launch_opens_once_a_full_ardia_frees_a_slot() {
    for (switch, window) in [
        ("--new-window", LaunchWindow::New),
        ("--incognito", LaunchWindow::Private),
    ] {
        let mut ardia = FullArdia::new(&[switch]);
        let before = ardia.app.store().snapshot().windows.len();
        let code = ardia.launch(true, |config, queue| {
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
fn a_link_an_ardia_read_before_it_hung_up_is_never_sent_again() {
    let dir = crate::test_folders::tempdir().expect("dir");
    let socket = private_folder(&dir, "data").join("ArdiaControl.sock");
    let listener = UnixListener::bind(&socket).expect("a listener");
    let server = std::thread::spawn(move || {
        let (stream, _) = listener.accept().expect("the launch");
        let mut request = String::new();
        BufReader::new(stream)
            .read_line(&mut request)
            .expect("a request");
        listener.set_nonblocking(true).expect("nonblocking");
        std::thread::sleep(Duration::from_millis(500));
        listener.accept().is_ok()
    });
    let opened = crate::instance::forward(&socket, &[LINK.into()], Duration::from_secs(2));
    assert_eq!(opened.expect("nothing was refused"), 0);
    assert!(
        !server.join().expect("the server"),
        "the link was sent again"
    );
}

#[test]
fn a_window_launch_to_an_ardia_that_stays_full_says_so() {
    let mut ardia = FullArdia::new(&["--new-window"]);
    let message = ardia
        .launch(false, |config, queue| {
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
