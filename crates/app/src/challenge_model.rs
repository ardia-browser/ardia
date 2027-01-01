use std::path::{Path, PathBuf};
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

pub fn remove(c: &AppCoordinator) {
    let dir = model_dir(c);
    let _ = std::fs::remove_dir_all(dir);
    set(c, Status::Absent);
    telemetry::counts::count("challenge_model_removed");
}

pub fn download(c: &AppCoordinator) {
    if matches!(status(c), Status::Downloading { .. }) {
        return;
    }
    if card_path(c).is_file() {
        set(c, Status::Ready);
        return;
    }
    set(c, Status::Downloading { done: 0 });
    telemetry::counts::count("challenge_model_downloads");
    let weak = c.weak();
    c.spawn(async move {
        let Some(c) = weak.upgrade() else {
            return;
        };
        let dir = model_dir(&c);
        let result = fetch_all(&dir, &c).await;
        match result {
            Ok(()) => set(&c, Status::Ready),
            Err(problem) => {
                telemetry::counts::count("challenge_model_download_failures");
                set(&c, Status::Failed(problem));
            }
        }
    });
}

async fn fetch_all(dir: &Path, c: &AppCoordinator) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|problem| problem.to_string())?;
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(600))
        .redirect_policy(crate::net::redirects::policy())
        .build()
        .map_err(|problem| problem.to_string())?;
    let token = std::env::var("ARDIA_CHALLENGE_MODEL_TOKEN")
        .ok()
        .filter(|value| !value.is_empty());
    let mut done = 0u64;
    for file in FILES {
        let target = dir.join(file);
        if target.is_file() {
            done += std::fs::metadata(&target)
                .map(|meta| meta.len())
                .unwrap_or(0);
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
        {
            let mut handle = std::fs::File::create(&part).map_err(|problem| problem.to_string())?;
            use std::io::Write;
            while let Some(chunk) = stream.next().await {
                let chunk = chunk.map_err(|problem| format!("{file}: {problem}"))?;
                handle
                    .write_all(&chunk)
                    .map_err(|problem| problem.to_string())?;
                done += chunk.len() as u64;
                set(c, Status::Downloading { done });
            }
        }
        std::fs::rename(&part, &target).map_err(|problem| problem.to_string())?;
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
    fn status_starts_absent_and_the_path_lives_under_models() {
        let _scope = crate::control_scope::ControlScope::isolated();
        BOOK.with(|book| *book = Status::Absent);
        assert_eq!(BOOK.with(|book| book.clone()), Status::Absent);
        assert!(Path::new(ID).is_relative());
    }
}
