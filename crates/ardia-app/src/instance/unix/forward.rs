use std::io;
use std::time::Duration;

use super::{LaunchConfig, Reply, RunningArdia};
use crate::launch_open::LaunchWindow;

pub(in crate::instance) fn window(config: &LaunchConfig, window: LaunchWindow, wait: Duration) -> i32 {
    let params = serde_json::json!({
        "private": window == LaunchWindow::Private,
        "urls": config.open_urls,
    });
    let answer = RunningArdia::connect(&config.socket_path(), wait)
        .and_then(|mut app| app.ask(0, crate::control_protocol::OPEN_WINDOW, params));
    match answer {
        Ok(Reply::Answered(result))
            if result["opened"] == true && result["links"] == config.open_urls.len() =>
        {
            return 0;
        }
        Ok(Reply::Answered(_)) => eprintln!("Ardia didn't confirm opening all requested links."),
        Ok(Reply::Refused { message, .. }) => eprintln!("Ardia refused the window: {message}"),
        Ok(Reply::Later) => eprintln!("Ardia didn't confirm opening the window in time."),
        Err(problem) => eprintln!("Couldn't ask the running Ardia to open a window: {problem}"),
    }
    1
}

pub(super) fn confirmed(running: &mut RunningArdia, urls: &[String]) -> io::Result<usize> {
    let mut confirmed = 0;
    for (index, url) in urls.iter().enumerate() {
        match running.ask(index + 1, "open_url", serde_json::json!({ "url": url }))? {
            Reply::Answered(_) => confirmed += 1,
            Reply::Later | Reply::Refused { .. } => break,
        }
    }
    Ok(confirmed)
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use crate::cli::{CliOutcome, LaunchConfig};
    use crate::instance::hand_off_with;
    use serde_json::{Value, json};
    use std::io::{BufRead, BufReader, Write};
    use std::os::unix::net::UnixListener;
    use std::path::Path;
    use std::time::Duration;

    fn launch(dir: &Path, switch: &str) -> Box<LaunchConfig> {
        let CliOutcome::Run(config) = crate::cli::parse(
            [
                "ardia".into(),
                "--data-dir".into(),
                dir.as_os_str().to_owned(),
                switch.into(),
                "https://a.test/".into(),
                "https://b.test/".into(),
            ],
            &|_| None,
        ) else {
            panic!("launch arguments")
        };
        config
    }

    #[test]
    fn mac_launch_hands_off_one_window_with_ordered_links() {
        for (switch, private) in [("--incognito", true), ("--new-window", false)] {
            let dir = tempfile::tempdir().unwrap();
            let mut config = launch(dir.path(), switch);
            let listener = UnixListener::bind(config.socket_path()).unwrap();
            let server = std::thread::spawn(move || {
                let (mut stream, _) = listener.accept().unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(3)))
                    .unwrap();
                let mut line = String::new();
                BufReader::new(&stream).read_line(&mut line).unwrap();
                let request: Value = serde_json::from_str(&line).unwrap();
                let reply = json!({"id":request["id"], "result":{"opened":true,"links":2}});
                writeln!(stream, "{reply}").unwrap();
                request
            });
            let code = hand_off_with(&mut config, None, Duration::ZERO, None);
            let request = server.join().unwrap();
            assert_eq!(request["method"], "open_window");
            assert_eq!(
                request["params"],
                json!({"private":private, "urls":["https://a.test/", "https://b.test/"]})
            );
            assert_eq!(code, 0);
        }
    }

    #[test]
    fn mac_launch_never_queues_private_links_when_the_socket_is_unavailable() {
        let dir = tempfile::tempdir().unwrap();
        let mut config = launch(dir.path(), "--incognito");
        let queue = dir.path().join("queue");
        assert_eq!(
            hand_off_with(&mut config, None, Duration::ZERO, Some(&queue)),
            1
        );
        assert!(!queue.exists());
    }
}
