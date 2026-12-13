use super::{DesktopEngine, DesktopTransport, EngineError, EngineResult, Value, json};

impl<T: DesktopTransport> DesktopEngine<T> {
    pub(super) fn host_info(&self) -> EngineResult<Value> {
        let info = self.sync("host.info", json!({}), 0)?;
        self.tab_containers
            .set(info.get("tabContainers").and_then(Value::as_bool));
        Ok(info)
    }

    pub(super) fn require_tab_containers(&self, container: Option<&str>) -> EngineResult<()> {
        let Some(container) = container else {
            return Ok(());
        };
        if !crate::types::valid_container_id(container) {
            return Err(EngineError::bad_argument("that is not a container id"));
        }
        self.on_owner()?;
        if self.tab_containers.get().is_none() {
            self.host_info()?;
        }
        if self.tab_containers.get() == Some(true) {
            Ok(())
        } else {
            Err(EngineError::Unsupported(
                "tab containers with this engine host",
            ))
        }
    }
}
