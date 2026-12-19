use std::ffi::c_char;

use serde_json::Value;

use super::super::{call_json, ensure_bridge_host, ffi};
use super::{CommandItem, MenuBar, MenuItem, Shortcut};
use crate::error::{EngineError, EngineResult};

impl MenuBar {
    pub fn titles(&self) -> Vec<&str> {
        self.menus.iter().map(|menu| menu.title.as_str()).collect()
    }

    pub fn commands(&self) -> Vec<&CommandItem> {
        fn walk<'a>(items: &'a [MenuItem], out: &mut Vec<&'a CommandItem>) {
            for item in items {
                match item {
                    MenuItem::Command(command) => out.push(command),
                    MenuItem::Submenu(menu) => walk(&menu.items, out),
                    MenuItem::Standard(_) | MenuItem::Separator => {}
                }
            }
        }
        let mut out = Vec::new();
        for menu in &self.menus {
            walk(&menu.items, &mut out);
        }
        out
    }

    pub fn shortcut_conflicts(&self) -> Vec<String> {
        fn walk(
            items: &[MenuItem],
            seen: &mut Vec<(Shortcut, String)>,
            conflicts: &mut Vec<String>,
        ) {
            for item in items {
                let (shortcut, action) = match item {
                    MenuItem::Command(c) => (
                        c.shortcut.as_ref(),
                        format!("{}:{}", c.command, c.arg.as_deref().unwrap_or("")),
                    ),
                    MenuItem::Standard(s) => (s.shortcut.as_ref(), s.action.clone()),
                    MenuItem::Submenu(menu) => {
                        walk(&menu.items, seen, conflicts);
                        continue;
                    }
                    MenuItem::Separator => continue,
                };
                let Some(shortcut) = shortcut.filter(|s| !s.key.is_empty()) else {
                    continue;
                };
                match seen.iter().find(|(known, _)| known == shortcut) {
                    Some((_, other)) if other != &action => {
                        conflicts.push(format!("{shortcut:?}: {other} and {action}"))
                    }
                    Some(_) => {}
                    None => seen.push((shortcut.clone(), action)),
                }
            }
        }
        let mut seen = Vec::new();
        let mut conflicts = Vec::new();
        for menu in &self.menus {
            walk(&menu.items, &mut seen, &mut conflicts);
        }
        conflicts
    }

    pub fn to_json(&self) -> EngineResult<Value> {
        serde_json::to_value(self).map_err(|e| EngineError::bad_argument(e.to_string()))
    }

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

    pub fn build_and_describe(&self) -> EngineResult<Value> {
        call_json(
            |json: *const c_char, out| unsafe { ffi::ardia_bridge_menu_build_describe(json, out) },
            self,
            false,
            || EngineError::NotStarted,
        )
    }
}
