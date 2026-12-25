use std::ffi::c_char;

use serde::Serialize;

use super::{MenuBar, MenuItem};
use crate::error::{EngineError, EngineResult};
use crate::macos::{call_json, ensure_bridge_host, ffi};

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ItemEnabled {
    pub menu: Vec<usize>,
    pub command: String,
    pub enabled: bool,
}

pub fn set_items_enabled(items: &[ItemEnabled]) -> EngineResult<()> {
    call_json(
        |json: *const c_char, _| unsafe { ffi::ardia_bridge_menu_set_enabled(json) },
        &serde_json::json!({ "items": items }),
        false,
        || EngineError::NotStarted,
    )
    .map(|_| ())
}

impl MenuBar {
    pub fn install(&self) -> EngineResult<()> {
        ensure_bridge_host()?;
        call_json(
            |json: *const c_char, _| unsafe { ffi::ardia_bridge_menu_install(json) },
            self,
            false,
            || EngineError::NotStarted,
        )
        .map(|_| ())
    }

    pub fn command_places(&self) -> Vec<(Vec<usize>, String)> {
        fn walk(items: &[MenuItem], at: &[usize], out: &mut Vec<(Vec<usize>, String)>) {
            for (index, item) in items.iter().enumerate() {
                match item {
                    MenuItem::Command(c) if c.arg.is_none() && c.command != "noop" => {
                        out.push((at.to_vec(), c.command.clone()));
                    }
                    MenuItem::Submenu(menu) => walk(&menu.items, &[at, &[index]].concat(), out),
                    _ => {}
                }
            }
        }
        let mut out = Vec::new();
        for (index, menu) in self.menus.iter().enumerate() {
            walk(&menu.items, &[index], &mut out);
        }
        out
    }
}
