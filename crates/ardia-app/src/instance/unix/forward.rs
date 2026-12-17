use std::io;
use std::time::Duration;

use super::{LaunchConfig, Reply, RunningArdia};
use crate::launch_open::{LAUNCH_URLS, LaunchWindow};

pub(in crate::instance) fn window(
    config: &LaunchConfig,
    window: LaunchWindow,
    wait: Duration,
    queue: Option<&std::path::Path>,
    who: &str,
) -> Result<i32, String> {
    let private = window == LaunchWindow::Private;
    let mut app = match RunningArdia::connect(&config.socket_path(), wait) {
        Ok(app) => app,
        Err(problem) => {
            if !private && let Some(code) = super::leave_for_later(config, queue, who) {
                return Ok(code);
            }
            return Err(format!(
                "Couldn't ask the running Ardia to open a window: {problem}"
            ));
        }
    };
    let mut remaining = config.open_urls.as_slice();
    let mut opened = 0;
    loop {
        let (urls, rest) = remaining.split_at(remaining.len().min(LAUNCH_URLS));
        let params = serde_json::json!({ "private": private, "urls": urls });
        let unconfirmed = |reason: &str| {
            format!(
                "Ardia confirmed {opened} of {} links. The outcome of the current request is unknown. {reason}",
                config.open_urls.len()
            )
        };
        let result = match app.ask(opened, crate::control_protocol::OPEN_WINDOW, params) {
            Ok(Reply::Answered(result)) => result,
            Ok(Reply::Refused { message, .. }) => {
                return Err(unconfirmed(&format!("Ardia refused the window: {message}")));
            }
            Ok(Reply::Later) => return Err(unconfirmed("Ardia didn't answer in time.")),
            Err(problem) => return Err(unconfirmed(&problem.to_string())),
        };
        let Some(links) = result["links"].as_u64().filter(|&n| {
            n <= urls.len() as u64
                && (result["opened"] == true
                    || (result["opened"] == false && n == 0 && !urls.is_empty()))
        }) else {
            return Err(unconfirmed("Ardia returned an invalid window reply."));
        };
        opened += links as usize;
        if links != urls.len() as u64 {
            return Err(format!(
                "Ardia opened {opened} of {} links.",
                config.open_urls.len()
            ));
        }
        if rest.is_empty() {
            return Ok(0);
        }
        remaining = rest;
    }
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

    fn serve(
        config: &LaunchConfig,
        mut replies: impl Iterator<Item = Option<Value>> + Send + 'static,
    ) -> std::thread::JoinHandle<Vec<Value>> {
        let listener = UnixListener::bind(config.socket_path()).unwrap();
        std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(3)))
                .unwrap();
            let mut requests = Vec::new();
            for line in BufReader::new(stream.try_clone().unwrap()).lines() {
                let request: Value = serde_json::from_str(&line.unwrap()).unwrap();
                let Some(mut answer) = replies.next().unwrap() else {
                    requests.push(request);
                    break;
                };
                if answer.is_null() {
                    let links = request["params"]["urls"].as_array().unwrap().len();
                    answer = json!({"result":{"opened":true,"links":links}});
                }
                answer["id"] = request["id"].clone();
                writeln!(stream, "{answer}").unwrap();
                requests.push(request);
            }
            requests
        })
    }

    fn hand_off(config: &mut LaunchConfig, reply: Value) -> (i32, Vec<Value>) {
        let server = serve(config, std::iter::repeat(Some(reply)));
        let queue = config.data_dir.join("queue");
        let code = hand_off_with(config, None, Duration::ZERO, Some(&queue));
        assert!(!queue.exists());
        (code, server.join().unwrap())
    }

    #[test]
    fn mac_launch_preserves_link_order_and_window_type_across_the_socket_limit() {
        for (switch, private) in [("--incognito", true), ("--new-window", false)] {
            for count in [0, 2, 64, 65] {
                let dir = tempfile::tempdir().unwrap();
                let mut config = launch(dir.path(), switch);
                config.open_urls = (0..count).map(|i| format!("https://a.test/{i}")).collect();
                let (code, requests) = hand_off(&mut config, Value::Null);
                assert_eq!(code, 0);
                assert_eq!(requests.len(), if count > 64 { 2 } else { 1 });
                for (i, request) in requests.iter().enumerate() {
                    let urls = &config.open_urls[i * 64..count.min((i + 1) * 64)];
                    assert_eq!(request["method"], "open_window");
                    assert_eq!(request["params"], json!({"private":private,"urls":urls}));
                }
            }
        }
    }

    #[test]
    fn mac_launch_does_not_retry_an_unconfirmed_window() {
        for switch in ["--incognito", "--new-window"] {
            for reply in [
                json!({"result":{"opened":true,"links":1}}),
                json!({"result":{"opened":true}}),
                json!({"result":{"opened":false,"links":2}}),
                json!({"result":{"opened":false,"links":0}}),
                json!({"error":{"code":"bad_request","message":"refused"}}),
                json!({"error":{"message":crate::control_protocol::NO_ANSWER_IN_TIME}}),
            ] {
                let dir = tempfile::tempdir().unwrap();
                let mut config = launch(dir.path(), switch);
                let (code, requests) = hand_off(&mut config, reply);
                assert_eq!(code, 1);
                assert_eq!(requests.len(), 1);
            }
        }
    }

    #[test]
    fn forwarded_window_reports_progress_after_a_failed_second_batch() {
        for reply in [
            Some(json!({"error":{"code":"refused","message":"refused"}})),
            Some(json!({"error":{"message":crate::control_protocol::NO_ANSWER_IN_TIME}})),
            Some(json!({"result":{"opened":true}})),
            None,
        ] {
            let dir = tempfile::tempdir().unwrap();
            let mut config = launch(dir.path(), "--new-window");
            config.open_urls = (0..65).map(|i| format!("https://a.test/{i}")).collect();
            let server = serve(&config, [Some(Value::Null), reply].into_iter());
            let error = super::window(
                &config,
                super::LaunchWindow::New,
                Duration::ZERO,
                None,
                "Ardia",
            )
            .unwrap_err();
            assert_eq!(server.join().unwrap().len(), 2);
            assert!(
                error.contains("64 of 65") && error.contains("unknown"),
                "{error}"
            );
        }
    }

    #[test]
    fn mac_launch_queues_only_regular_links_when_the_socket_is_unavailable() {
        let dir = tempfile::tempdir().unwrap();
        let queue = dir.path().join("queue");
        let mut private = launch(dir.path(), "--incognito");
        assert_eq!(
            hand_off_with(&mut private, None, Duration::ZERO, Some(&queue)),
            1
        );
        assert!(!queue.exists());
        let mut regular = launch(dir.path(), "--new-window");
        assert_eq!(
            hand_off_with(&mut regular, None, Duration::ZERO, Some(&queue)),
            0
        );
        assert_eq!(crate::instance::take_queued(&queue), regular.open_urls);
    }
}
