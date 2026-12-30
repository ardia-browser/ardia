#![cfg(unix)]

use app::cli::{CliOutcome, LaunchConfig};
use app::control_doorbell::{Outcome, refusal_line};
use app::instance::{forward, hand_off_with, take_queued};
use app::ipc::socket::{ControlServer, MAX_CONNECTIONS};
use app::{AppCoordinator, CoordinatorConfig};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

const LINK: &str = "https://handed.example/";

fn turn_away_one(listener: UnixListener, then: impl FnOnce() + Send + 'static) {
    std::thread::spawn(move || {
        let (mut launch, _) = listener.accept().expect("the launch");
        then();
        drop(listener);
        writeln!(launch, "{}", refusal_line(Outcome::Full)).expect("turned away");
    });
}

fn private(folder: &Path) {
    std::fs::set_permissions(folder, std::fs::Permissions::from_mode(0o700)).expect("private");
}

fn private_folder(dir: &tempfile::TempDir) -> PathBuf {
    private(dir.path());
    let folder = std::fs::canonicalize(dir.path())
        .expect("real")
        .join("data");
    std::fs::create_dir(&folder).expect("folder");
    private(&folder);
    folder
}

struct FullArdia {
    app: Arc<AppCoordinator>,
    config: Box<LaunchConfig>,
    queue: PathBuf,
    held: Vec<UnixStream>,
    _server: ControlServer,
    _dir: tempfile::TempDir,
    _scope: app::control_scope::Entered,
}

impl FullArdia {
    fn new() -> Self {
        let scope = app::control_scope::ControlScope::isolated();
        let dir = tempfile::tempdir().expect("dir");
        let data = private_folder(&dir);
        let store = Arc::new(state::BrowserStore::in_memory(
            state::BrowserState::from_session(
                state::persistence::session::SessionData::fresh(Default::default()),
                1_795_000_000_000,
            ),
            state::ids::IdGen::with_launch("full-socket"),
        ));
        let engine: Arc<dyn engine::BrowserEngine> = Arc::new(engine::MockBrowserEngine::started());
        let app = AppCoordinator::new(
            store,
            engine,
            CoordinatorConfig {
                data_dir: Some(data.clone()),
                ..Default::default()
            },
        );
        app.set_waker(|| {});
        app.start();
        app.pump();

        let args = vec![
            "ardia".into(),
            "--data-dir".into(),
            data.into_os_string(),
            LINK.into(),
        ];
        let CliOutcome::Run(config) = app::cli::parse(args, &|_| None) else {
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
        turn_away_one(full, move || {
            std::fs::rename(&server, &socket).expect("the server back");
            drop(slot);
        });
    }

    fn launch<T: Send>(&mut self, launch: impl FnOnce(&mut LaunchConfig, &Path) -> T + Send) -> T {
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
fn a_second_launch_opens_its_link_once_a_full_ardia_frees_a_slot() {
    let mut ardia = FullArdia::new();
    ardia.free_a_slot_once_the_launch_is_turned_away();
    let code = ardia
        .launch(|config, queue| hand_off_with(config, None, Duration::from_secs(15), Some(queue)));
    assert_eq!(code, 0, "a slot freed mid-wait, so the link must open");
    assert_eq!(ardia.opened(), 1);
    assert!(take_queued(&ardia.queue).is_empty());
}

#[test]
fn a_hand_off_to_an_ardia_that_stays_full_says_so_at_its_deadline() {
    let mut ardia = FullArdia::new();
    let wait = Duration::from_millis(500);
    let started = Instant::now();
    let refused = ardia.launch(|config, _| forward(&config.socket_path(), &config.open_urls, wait));
    assert_eq!(
        refused.map_err(|problem| problem.to_string()),
        Err("every control connection is in use".to_owned())
    );
    let waited = started.elapsed();
    assert!(waited >= wait - Duration::from_millis(100), "{waited:?}");
    assert!(waited < Duration::from_secs(10), "{waited:?}");
    let code = ardia.launch(|config, queue| hand_off_with(config, None, wait, Some(queue)));
    assert_eq!(code, 1);
    assert_eq!(ardia.opened(), 0);
    assert!(
        take_queued(&ardia.queue).is_empty(),
        "a link the launch gave up on must not open later"
    );
}

#[test]
fn an_ardia_that_stops_listening_during_the_retries_is_not_called_full() {
    let dir = tempfile::tempdir().expect("dir");
    let socket = private_folder(&dir).join("ArdiaControl.sock");
    turn_away_one(UnixListener::bind(&socket).expect("a full socket"), || {});
    let refused = forward(&socket, &[LINK.into()], Duration::from_millis(500));
    assert_eq!(
        refused.map_err(|problem| problem.kind()),
        Err(std::io::ErrorKind::ConnectionRefused)
    );
}

#[test]
fn a_link_an_ardia_read_before_it_hung_up_is_never_sent_again() {
    let dir = tempfile::tempdir().expect("dir");
    let socket = private_folder(&dir).join("ArdiaControl.sock");
    let listener = UnixListener::bind(&socket).expect("a listener");
    let server = std::thread::spawn(move || {
        let (stream, _) = listener.accept().expect("the launch");
        let mut request = String::new();
        BufReader::new(stream)
            .read_line(&mut request)
            .expect("a request");
        assert!(request.ends_with('\n'));
        listener
    });
    let opened = forward(&socket, &[LINK.into()], Duration::from_secs(2));
    assert_eq!(opened.expect("nothing was refused"), 0);
    let listener = server.join().expect("the server");
    listener.set_nonblocking(true).expect("nonblocking");
    assert_eq!(
        listener
            .accept()
            .expect_err("the link was sent again")
            .kind(),
        std::io::ErrorKind::WouldBlock
    );
}
