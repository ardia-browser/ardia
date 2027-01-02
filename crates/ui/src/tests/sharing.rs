pub(crate) use super::support::Telemetry as Sharing;
use super::support::start_telemetry;

pub(crate) fn on(tag: &str) -> Sharing {
    start_telemetry(tag, "11111111-2222-4333-8444-55555555555a")
}

impl Sharing {
    pub(crate) fn taken(&self, field: &str) -> u64 {
        telemetry::counts::take(self.on.as_ref())
            .get(field)
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(0)
    }
}
