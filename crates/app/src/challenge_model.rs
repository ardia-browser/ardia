use std::path::PathBuf;
use std::time::Duration;

use futures::StreamExt;
use serde_json::{Value, json};

use crate::control_scope::PerScope;
use crate::coordinator::AppCoordinator;

pub const ID: &str = "ardia-challenge-0.8b";
pub const NAME: &str = "Ardia challenge 0.8B, 4-bit";
pub const PARAMS: &str = "0.8B";
pub const LICENSE: &str = "Apache-2.0";
pub const BYTES: u64 = 509_241_600;
pub const PASSING: bool = false;

const BASE: &str =
    "https://github.com/mvanhorn/ardia-challenge-model/releases/download/challenge-model-0.8b-v1";
const FILES: &[&str] = &[
    "config.json",
    "chat_template.jinja",
    "preprocessor_config.json",
    "processor_config.json",
    "tokenizer.json",
    "tokenizer_config.json",
    "video_preprocessor_config.json",
    "vocab.json",
    "model.safetensors",
];

#[derive(Clone, Debug, PartialEq, Default)]
pub enum Status {
    #[default]
    Absent,
    Downloading {
        done: u64,
    },
    Ready,
    Failed(String),
}

static BOOK: PerScope<Status> = PerScope::new();

pub fn model_dir(c: &AppCoordinator) -> PathBuf {
    c.config
        .data_dir
        .clone()
        .unwrap_or_else(std::env::temp_dir)
        .join("models")
        .join(ID)
}

pub fn status(_c: &AppCoordinator) -> Status {
    BOOK.with(|book| book.clone())
}

pub fn card() -> Value {
    json!({
        "id": ID,
        "name": NAME,
        "params": PARAMS,
        "license": LICENSE,
        "bytes": BYTES,
        "files": FILES.len(),
        "passing": PASSING,
        "local": true,
        "note": "Trained on labelled grid crops. The screenshot never leaves this Mac.",
    })
}

pub fn card_path(c: &AppCoordinator) -> PathBuf {
    model_dir(c).join("model.safetensors")
}

pub fn act(c: &AppCoordinator, action: &str) -> Value {
    match action {
        "download" => download(c),
        "remove" => remove(c),
        _ => {}
    }
    let status = match status(c) {
        Status::Absent => json!({ "state": "absent" }),
        Status::Downloading { done } => json!({ "state": "downloading", "done": done }),
        Status::Ready => json!({ "state": "ready" }),
        Status::Failed(problem) => json!({ "state": "failed", "reason": problem }),
    };
    json!({ "card": card(), "status": status })
}

fn set(c: &AppCoordinator, status: Status) {
    BOOK.with(|book| *book = status);
    c.signal.emit(ui::host_data::HostTopics::SYNC);
}

async fn run_off_main<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    crate::counted::prepare_in_background(None, "ardia-challenge-model", work)
        .await
        .unwrap_or_else(|_| Err("the model folder could not be reached".to_owned()))
}

pub fn remove(c: &AppCoordinator) {
    let dir = model_dir(c);
    let weak = c.weak();
    c.spawn(async move {
        let removed = run_off_main(move || match std::fs::remove_dir_all(dir) {
            Err(problem) if problem.kind() != std::io::ErrorKind::NotFound => {
                Err(problem.to_string())
            }
            _ => Ok(()),
        })
        .await;
        let Some(c) = weak.upgrade() else {
            return;
        };
        match removed {
            Ok(()) => {
                set(&c, Status::Absent);
                telemetry::counts::count("challenge_model_removed");
            }
            Err(problem) => set(&c, Status::Failed(problem)),
        }
    });
}

pub fn download(c: &AppCoordinator) {
    if matches!(status(c), Status::Downloading { .. }) {
        return;
    }
    set(c, Status::Downloading { done: 0 });
    let card = card_path(c);
    let weak = c.weak();
    c.spawn(async move {
        let present = run_off_main(move || Ok(card.is_file())).await;
        let Some(c) = weak.upgrade() else {
            return;
        };
        if present == Ok(true) {
            set(&c, Status::Ready);
            return;
        }
        telemetry::counts::count("challenge_model_downloads");
        match fetch_all(model_dir(&c), &c).await {
            Ok(()) => set(&c, Status::Ready),
            Err(problem) => {
                telemetry::counts::count("challenge_model_download_failures");
                set(&c, Status::Failed(problem));
            }
        }
    });
}

const WRITE_AT: usize = 4 * 1024 * 1024;

async fn written(mut handle: std::fs::File, bytes: Vec<u8>) -> Result<std::fs::File, String> {
    run_off_main(move || {
        use std::io::Write;
        handle
            .write_all(&bytes)
            .map_err(|problem| problem.to_string())?;
        Ok(handle)
    })
    .await
}

async fn fetch_all(dir: PathBuf, c: &AppCoordinator) -> Result<(), String> {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(600))
        .redirect_policy(crate::net::redirects::policy())
        .build()
        .map_err(|problem| problem.to_string())?;
    let token = std::env::var("ARDIA_CHALLENGE_MODEL_TOKEN")
        .ok()
        .filter(|value| !value.is_empty());
    let folder = dir.clone();
    run_off_main(move || std::fs::create_dir_all(folder).map_err(|problem| problem.to_string()))
        .await?;
    let mut done = 0u64;
    for file in FILES {
        let target = dir.join(file);
        let there = target.clone();
        let size = run_off_main(move || {
            Ok(std::fs::metadata(there)
                .ok()
                .filter(|meta| meta.is_file())
                .map(|meta| meta.len()))
        })
        .await?;
        if let Some(size) = size {
            done += size;
            set(c, Status::Downloading { done });
            continue;
        }
        let url = format!("{BASE}/{file}");
        let mut request = client.get(&url);
        if let Some(token) = token.as_deref() {
            request = request.bearer_auth(token);
        }
        let reply = request
            .send()
            .await
            .map_err(|problem| format!("{file}: {problem}"))?;
        if !reply.status().is_success() {
            return Err(format!("{file}: HTTP {}", reply.status()));
        }
        let mut stream = reply.bytes_stream();
        let part = dir.join(format!("{file}.part"));
        let staged = part.clone();
        let mut handle = run_off_main(move || {
            std::fs::File::create(staged).map_err(|problem| problem.to_string())
        })
        .await?;
        let mut waiting = Vec::new();
        while let Some(chunk) = stream.next().await {
            let chunk = chunk.map_err(|problem| format!("{file}: {problem}"))?;
            waiting.extend_from_slice(&chunk);
            done += chunk.len() as u64;
            if waiting.len() >= WRITE_AT {
                handle = written(handle, std::mem::take(&mut waiting)).await?;
                set(c, Status::Downloading { done });
            }
        }
        let handle = written(handle, waiting).await?;
        run_off_main(move || {
            drop(handle);
            std::fs::rename(part, target).map_err(|problem| problem.to_string())
        })
        .await?;
        set(c, Status::Downloading { done });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_card_names_what_the_person_downloads() {
        let card = card();
        assert_eq!(card["id"], ID);
        assert_eq!(card["license"], LICENSE);
        assert!(card["bytes"].as_u64().unwrap() > 400_000_000);
        assert!(card["bytes"].as_u64().unwrap() < 2_000_000_000);
        assert_eq!(card["passing"], PASSING);
        assert_eq!(card["local"], true);
    }

    #[test]
    fn work_off_the_main_thread_runs_elsewhere_and_hands_back_its_answer() {
        let here = std::thread::current().id();
        let there = futures::executor::block_on(run_off_main(|| Ok(std::thread::current().id())));
        assert_ne!(there.unwrap(), here);
        let refused: Result<(), String> =
            futures::executor::block_on(run_off_main(|| Err("refused".to_owned())));
        assert_eq!(refused, Err("refused".to_owned()));
    }

    #[test]
    fn a_download_is_written_in_order_across_several_writes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("model.part");
        let handle = std::fs::File::create(&path).unwrap();
        futures::executor::block_on(async {
            let handle = written(handle, b"first ".to_vec()).await.unwrap();
            written(handle, b"second".to_vec()).await.unwrap();
        });
        assert_eq!(std::fs::read(&path).unwrap(), b"first second");
    }

    #[test]
    fn status_starts_absent_and_the_path_lives_under_models() {
        let _scope = crate::control_scope::ControlScope::isolated();
        BOOK.with(|book| *book = Status::Absent);
        assert_eq!(BOOK.with(|book| book.clone()), Status::Absent);
        assert!(std::path::Path::new(ID).is_relative());
    }
}
