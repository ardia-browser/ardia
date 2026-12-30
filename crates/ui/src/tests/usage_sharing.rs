use std::time::Duration;

use super::support::{Telemetry, start_telemetry};

pub(crate) struct Sharing {
    telemetry: Telemetry,
}

pub(crate) fn sharing_on(tag: &str) -> Sharing {
    Sharing::start(tag, "11111111-2222-4333-8444-555555555562")
}

impl Sharing {
    pub(super) fn start(tag: &str, install_id: &str) -> Self {
        Self {
            telemetry: start_telemetry(tag, install_id),
        }
    }

    pub(crate) fn events(&self, name: &str) -> Vec<serde_json::Map<String, serde_json::Value>> {
        let client = telemetry::client::client().expect("telemetry is running");
        assert!(
            client.persist_now(Duration::from_secs(5)),
            "the local log was written"
        );
        let Ok(days) = std::fs::read_dir(self.telemetry.dir.join("Telemetry").join("local")) else {
            return Vec::new();
        };
        let mut paths: Vec<_> = days.filter_map(Result::ok).map(|d| d.path()).collect();
        paths.sort();
        paths
            .iter()
            .filter_map(|path| std::fs::read_to_string(path).ok())
            .flat_map(|text| text.lines().map(str::to_owned).collect::<Vec<_>>())
            .filter_map(|line| serde_json::from_str::<serde_json::Value>(&line).ok())
            .filter(|line| line["event"] == name)
            .filter_map(|line| line["properties"].as_object().cloned())
            .collect()
    }

    pub(super) fn take_counts(&self) -> impl Fn(&str) -> u64 {
        let counts = self.taken();
        move |field| Self::count_of(&counts, field)
    }

    pub(crate) fn taken(&self) -> serde_json::Map<String, serde_json::Value> {
        telemetry::counts::take(self.telemetry.on.as_ref())
    }

    pub(crate) fn timings_taken(&self) -> serde_json::Map<String, serde_json::Value> {
        telemetry::perf::take(self.telemetry.on.as_ref())
    }

    pub(crate) fn count_of(
        fields: &serde_json::Map<String, serde_json::Value>,
        field: &str,
    ) -> u64 {
        fields
            .get(field)
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(0)
    }

    pub(crate) fn take_one(&self, field: &str) -> u64 {
        Self::count_of(&self.taken(), field)
    }
}

impl Drop for Sharing {
    fn drop(&mut self) {
        telemetry::client::stop();
        let _ = std::fs::remove_dir_all(&self.telemetry.dir);
    }
}
