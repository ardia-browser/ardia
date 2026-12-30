#[derive(Default)]
pub(crate) struct Launcher;

impl Launcher {
    pub(crate) fn update(
        &self,
        _: &crate::coordinator::AppCoordinator,
        event: Option<&serde_json::Value>,
    ) {
        if event.is_some() {
            log::warn!("unexpected Linux launcher event");
        }
    }
}
