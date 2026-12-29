use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::kit::{bad, failed, refused};
use super::table::{Done, SocketMethod, method};
use super::targets::{STOPPED, Serving};
use crate::coordinator::AppCoordinator;

fn read(c: &AppCoordinator, connection: u64, params: Value, done: Done) {
    let started = Instant::now();
    let image = match params.get("image").and_then(Value::as_str) {
        Some(path) if !path.is_empty() => path.to_owned(),
        _ => {
            return done(Err(bad(
                "challenges.read needs an image path from tabs.screenshot.",
            )));
        }
    };
    let rows = params.get("rows").and_then(Value::as_u64).unwrap_or(3);
    let cols = params.get("cols").and_then(Value::as_u64).unwrap_or(3);
    let target = params
        .get("target")
        .and_then(Value::as_str)
        .unwrap_or("the challenge tiles")
        .to_owned();
    let serving = Serving::new(c, connection, "challenges.read");
    let weak = c.weak();
    c.spawn(async move {
        let Some(c) = weak.upgrade() else {
            return done(Err(failed(STOPPED)));
        };
        let request = json!({ "image": image, "rows": rows, "cols": cols, "target": target });
        let asked = crate::challenge_helper::ask(&c, request);
        if let Err(problem) = serving.still() {
            return done(Err(problem));
        }
        match asked {
            Ok(answer) => {
                ardia_telemetry::counts::count("challenge_read_ok");
                done(Ok(
                    json!({ "answer": answer, "tookMs": started.elapsed().as_millis() as u64 }),
                ))
            }
            Err(problem) if problem.contains("no local challenge helper") => done(Err(refused(
                "No local challenge helper is installed; set challengeSolver to off or install one.",
            ))),
            Err(problem) => {
                ardia_telemetry::counts::count("challenge_read_failed");
                done(Err(failed(problem)))
            }
        }
    });
}

pub const METHODS: &[SocketMethod] = &[method! {
    "challenges.read", false, Later(read) wait Some(Duration::from_secs(30)), "{answer, tookMs}",
    "Ask the local challenge helper what to click. Give it an image path from tabs.screenshot, the grid rows and columns, and the target text; it answers the cells, a drag or text as JSON. Ardia itself never reads the image",
    json!({ "type": "object", "properties": {
        "image": { "type": "string", "description": "Path to a crop saved from tabs.screenshot" },
        "rows": { "type": "integer", "minimum": 1, "maximum": 8 },
        "cols": { "type": "integer", "minimum": 1, "maximum": 8 },
        "target": { "type": "string", "description": "The provider's instruction, such as crosswalks" }
    }, "required": ["image"], "additionalProperties": false })
}];
