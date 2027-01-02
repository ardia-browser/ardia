use crate::control_protocol::OPEN_WINDOW;
use crate::ipc::wire::MAX_LINE;
use serde_json::{Value, json};
use std::io;
use std::path::Path;
use std::time::{Duration, Instant};

use super::{LaunchConfig, Reply, RunningArdia};
use crate::instance::{LinkAttempt, LinkDelivery, every_connection_in_use, forward_lines_before};
use crate::launch_open::{LAUNCH_URLS, LaunchWindow};

#[cfg(test)]
mod retry_tests;

impl RunningArdia {
    fn reconnect(socket: &Path, deadline: Instant) -> io::Result<Option<Self>> {
        let left = || deadline.saturating_duration_since(Instant::now());
        std::thread::sleep(left().min(Duration::from_millis(100)));
        if left().is_zero() {
            return Ok(None);
        }
        Self::connect(socket, left()).map(Some)
    }
}

pub(in crate::instance) fn forward_recording(
    socket: &Path,
    urls: &[String],
    deliveries: &mut [LinkDelivery],
    wait: Duration,
    activation: engine::LinkActivation,
) -> io::Result<()> {
    let deadline = Instant::now() + wait;
    forward_links(
        urls,
        deliveries,
        activation,
        RunningArdia::connect(socket, wait)?,
        || RunningArdia::reconnect(socket, deadline),
    )
}

fn forward_links<R: io::BufRead, W: io::Write>(
    urls: &[String],
    deliveries: &mut [LinkDelivery],
    activation: engine::LinkActivation,
    mut app: RunningArdia<R, W>,
    mut reconnect: impl FnMut() -> io::Result<Option<RunningArdia<R, W>>>,
) -> io::Result<()> {
    let mut full = false;
    loop {
        let attempt = forward_lines_before(
            &mut app.reader,
            &mut app.writer,
            urls,
            deliveries,
            activation.clone(),
            || true,
        );
        match attempt {
            LinkAttempt::Done => return Ok(()),
            LinkAttempt::Unsent if deliveries.contains(&LinkDelivery::Opened) => return Ok(()),
            LinkAttempt::Full => full = true,
            LinkAttempt::Unsent => {}
        }
        match reconnect() {
            Ok(Some(next)) => app = next,
            Ok(None) => break,
            Err(problem) if deliveries.iter().all(|sent| *sent == LinkDelivery::Pending) => {
                return Err(problem);
            }
            Err(problem) => {
                log::warn!("the running Ardia stopped answering: {problem}");
                return Ok(());
            }
        }
    }
    if full {
        return Err(io::Error::new(
            io::ErrorKind::ResourceBusy,
            "every control connection is in use",
        ));
    }
    Ok(())
}

pub(crate) fn window(
    config: &LaunchConfig,
    window: LaunchWindow,
    wait: Duration,
    queue: Option<&Path>,
    who: &str,
) -> Result<i32, String> {
    let private = window == LaunchWindow::Private;
    let deadline = Instant::now() + wait;
    let socket = config.socket_path();
    let unreachable = |problem: io::Error| {
        if !private && let Some(code) = super::leave_for_later(config, queue, who) {
            return Ok(code);
        }
        Err(format!(
            "Couldn't ask the running Ardia to open a window: {problem}"
        ))
    };
    let mut app = match RunningArdia::connect(&socket, wait) {
        Ok(app) => app,
        Err(problem) => return unreachable(problem),
    };
    while !send(&mut app, private, &config.open_urls)? {
        app = match RunningArdia::reconnect(&socket, deadline) {
            Ok(Some(next)) => next,
            Ok(None) => {
                return Err(every_connection_in_use(
                    who,
                    &config.data_dir,
                    "no window opened",
                ));
            }
            Err(problem) => return unreachable(problem),
        };
    }
    Ok(0)
}

fn batch(id: usize, private: bool, urls: &[String], continuation: Option<&str>) -> (usize, Value) {
    let mut params = json!({"private":private,"urls":[],"more":false});
    if let Some(key) = continuation {
        params["continuation"] = json!(key);
    }
    let frame = json!({"id":id,"method":OPEN_WINDOW,"params":params});
    let mut bytes = frame.to_string().len() + 1;
    let mut count = 0;
    for url in urls.iter().take(LAUNCH_URLS) {
        bytes += json!(url).to_string().len() + usize::from(count > 0);
        if bytes > MAX_LINE {
            break;
        }
        count += 1;
    }
    params["urls"] = json!(&urls[..count]);
    params["more"] = json!(count < urls.len());
    (count, params)
}

fn send(app: &mut RunningArdia, private: bool, urls: &[String]) -> Result<bool, String> {
    let mut offset = 0;
    let mut accepted = 0;
    let mut continuation: Option<String> = None;
    let mut skipped = Vec::new();
    loop {
        let (count, params) = batch(offset, private, &urls[offset..], continuation.as_deref());
        if count == 0 && offset < urls.len() {
            skipped.push(offset + 1);
            offset += 1;
            if offset == urls.len() {
                break;
            }
            continue;
        }
        let progress = || {
            format!(
                "Ardia confirmed {accepted} of {} links before this request",
                urls.len()
            )
        };
        let reply = match app.ask(offset, OPEN_WINDOW, params) {
            Ok(Reply::Answered(value)) => value,
            Ok(Reply::Full) if continuation.is_none() => return Ok(false),
            Ok(Reply::Full) => {
                return Err(format!(
                    "{}. Every control connection is in use. Outcome unknown.",
                    progress()
                ));
            }
            Ok(Reply::Refused { code, message })
                if code == "unknown_method"
                    || (code == "bad_request"
                        && message.starts_with("open_window: This method takes no more ")) =>
            {
                return Err(format!(
                    "{}. The running version of Ardia does not support launch handoff. Restart Ardia with the updated build.",
                    progress()
                ));
            }
            Ok(Reply::Refused { message, .. }) => {
                return Err(format!(
                    "{}. Request refused: {message}. Outcome unknown.",
                    progress()
                ));
            }
            Ok(Reply::Later) => {
                return Err(format!(
                    "{}. The request timed out. Outcome unknown.",
                    progress()
                ));
            }
            Err(error) => return Err(format!("{}. Outcome unknown: {error}", progress())),
        };
        let indices = reply["accepted"]
            .as_array()
            .ok_or_else(|| format!("{}. Invalid response. Outcome unknown.", progress()))?;
        let mut next = indices.iter().peekable();
        for index in 0..count {
            if next.next_if(|item| **item == index).is_none() {
                skipped.push(offset + index + 1);
            }
        }
        if next.next().is_some() {
            return Err(format!(
                "{}. Invalid link positions. Outcome unknown.",
                progress()
            ));
        }
        accepted += indices.len();
        offset += count;
        if let Some(reason) = reply.get("stopped") {
            let message = match (reason.as_str(), reply.get("continuation")) {
                (Some(crate::launch_open::PROFILE_CHANGED), None) => {
                    "The window switched profiles."
                }
                (Some(crate::launch_open::WINDOW_CLOSED), None) => "The launch window closed.",
                _ => {
                    return Err(format!(
                        "Invalid stop response. Ardia confirmed {accepted} of {} links.",
                        urls.len()
                    ));
                }
            };
            skipped.extend(offset + 1..=urls.len());
            return Err(format!(
                "{message} Ardia confirmed {accepted} of {} links. Skipped positions: {skipped:?}",
                urls.len()
            ));
        }
        if offset == urls.len() {
            break;
        }
        let key = reply["continuation"]
            .as_str()
            .filter(|s| !s.is_empty() && s.len() <= 64)
            .ok_or_else(|| {
                format!(
                    "Ardia confirmed {accepted} of {} links but provided no valid continuation.",
                    urls.len()
                )
            })?;
        continuation = Some(key.to_owned());
    }
    if !skipped.is_empty() {
        return Err(format!(
            "Ardia accepted {accepted} of {} links. Skipped positions: {skipped:?}",
            urls.len()
        ));
    }
    Ok(true)
}

pub(super) fn confirmed(running: &mut RunningArdia, urls: &[String]) -> io::Result<usize> {
    let mut confirmed = 0;
    for (index, url) in urls.iter().enumerate() {
        match running.ask(index + 1, "open_url", serde_json::json!({ "url": url }))? {
            Reply::Answered(_) => confirmed += 1,
            Reply::Full | Reply::Later | Reply::Refused { .. } => break,
        }
    }
    Ok(confirmed)
}

#[test]
fn escaped_urls_fit_the_wire_limit_including_the_newline() {
    let url = format!("https://a.test/{}", "\"".repeat(MAX_LINE / 4));
    let urls = vec![url.clone(), url];
    let (count, params) = batch(64, true, &urls, Some("next"));
    let line = json!({"id":64,"method":OPEN_WINDOW,"params":params}).to_string();
    assert_eq!(count, 1);
    assert!(line.len() < MAX_LINE);
    assert_eq!(params["more"], true);
}
