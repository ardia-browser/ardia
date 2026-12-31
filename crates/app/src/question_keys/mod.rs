pub use crate::platform::question_keys::install;

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use serde_json::{Value, json};

    use crate::platform::question_keys_report::{KeyBehindQuestion, Reported};

    fn press(question: isize, key_code: u16) -> KeyBehindQuestion {
        KeyBehindQuestion {
            question,
            window_kind: "main",
            key_code,
            app_active: true,
        }
    }

    fn warnings(presses: &[KeyBehindQuestion]) -> Vec<Value> {
        let started = crate::telemetry::test_client::start_isolated(true);
        let reported = Reported::default();
        for press in presses {
            reported.report(*press);
        }
        assert!(started.client.persist_now(Duration::from_secs(60)));
        let local = started.folder().join("Telemetry").join("local");
        std::fs::read_dir(local)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|day| std::fs::read_to_string(day.path()).ok())
            .flat_map(|text| {
                text.lines()
                    .filter_map(|line| serde_json::from_str::<Value>(line).ok())
                    .collect::<Vec<_>>()
            })
            .filter(|line| line["kind"] == "log")
            .collect()
    }

    #[test]
    fn a_key_press_behind_a_question_is_warned_about_once_per_question() {
        let lines = warnings(&[press(7, 53), press(7, 36), press(8, 36), press(7, 53)]);

        assert_eq!(lines.len(), 2, "{lines:?}");
        for line in &lines {
            assert_eq!(line["level"], "warn");
            assert_eq!(line["sent"], true);
            assert_eq!(
                line["message"],
                "Checks disagree: a key press reached a window behind an open question"
            );
        }
        for (line, key) in lines.iter().zip(["escape", "return"]) {
            let mut attributes = line["attributes"].clone();
            attributes
                .as_object_mut()
                .expect("attributes")
                .remove("$session_id");
            assert_eq!(
                attributes,
                json!({"window_kind": "main", "key": key, "app_active": true})
            );
        }
    }

    #[test]
    fn a_key_is_named_only_as_return_escape_or_other() {
        let presses: Vec<KeyBehindQuestion> = [36, 76, 53, 0, 49]
            .into_iter()
            .zip(1..)
            .map(|(key_code, question)| press(question, key_code))
            .collect();

        let keys: Vec<Value> = warnings(&presses)
            .into_iter()
            .map(|line| line["attributes"]["key"].clone())
            .collect();

        assert_eq!(keys, ["return", "return", "escape", "other", "other"]);
    }
}
