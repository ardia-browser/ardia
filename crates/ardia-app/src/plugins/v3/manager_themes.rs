use std::path::PathBuf;

use ardia_shell::ThemePalette;

use super::super::grants;
use super::super::host::ThemeInfo;
use super::super::manifest::ManifestV3;
use super::super::{options, theme_files};
use super::Manager;

impl Manager {
    pub(super) fn remember_default(&self) {
        if self.boot.lock().is_some() {
            return;
        }
        let shown = self
            .default_theme()
            .map(|(plugin, theme)| grants::LastDefault { plugin, theme });
        if let Err(problem) = self.book.lock().remember_default(shown) {
            log::warn!(target: "ardia_app::plugins::v3", "{problem}");
        }
    }

    pub fn default_theme(&self) -> Option<(String, String)> {
        if let Some(boot) = self.boot.lock().as_ref() {
            return Some((boot.plugin.clone(), boot.theme.clone()));
        }
        let book = self.book.lock();
        self.plugins
            .lock()
            .iter()
            .filter_map(|(id, entry)| {
                let running = entry.running.as_ref()?;
                let theme = running.manifest.default_theme()?;
                let claim = book.declared(id)?.default_claim;
                (claim > 0).then(|| (claim, id.clone(), theme.id.clone()))
            })
            .max_by_key(|(claim, _, _)| *claim)
            .map(|(_, plugin, theme)| (plugin, theme))
    }

    pub(super) fn active_theme(&self, plugin: &str, id: &str) -> Option<(PathBuf, ManifestV3)> {
        let offers = |manifest: &ManifestV3| manifest.themes.iter().any(|theme| theme.id == id);
        if let Some(boot) = self.boot.lock().as_ref()
            && boot.plugin == plugin
            && offers(&boot.manifest)
        {
            return Some((boot.dir.clone(), boot.manifest.clone()));
        }
        self.plugins.lock().get(plugin).and_then(|entry| {
            let running = entry.running.as_ref()?;
            offers(&running.manifest).then(|| (running.dir.clone(), running.manifest.clone()))
        })
    }

    pub fn theme_mark(&self, plugin: &str, id: &str) -> Option<String> {
        let (_, manifest) = self.active_theme(plugin, id)?;
        let hash = manifest.capability_hash();
        let signature = options::theme_signature(&manifest, &self.options_on(&manifest));
        Some(
            if manifest.options.iter().any(|option| option.theme.is_some()) {
                format!("v3:{hash}:{signature}")
            } else {
                format!("v3:{hash}")
            },
        )
    }

    pub fn theme_folder(&self, plugin: &str) -> Option<PathBuf> {
        if let Some(boot) = self.boot.lock().as_ref()
            && boot.plugin == plugin
        {
            return std::fs::canonicalize(&boot.dir).ok();
        }
        let dir = self
            .plugins
            .lock()
            .get(plugin)?
            .running
            .as_ref()
            .filter(|running| !running.manifest.themes.is_empty())?
            .dir
            .clone();
        std::fs::canonicalize(dir).ok()
    }

    pub fn theme_text(&self, plugin: &str, id: &str) -> Option<Result<(String, String), String>> {
        let (dir, manifest) = self.active_theme(plugin, id)?;
        let theme = manifest.themes.iter().find(|theme| theme.id == id)?;
        let on = self.options_on(&manifest);
        Some(
            options::compose(&dir, plugin, theme, &manifest, &on)
                .map(|text| (theme_files::label(plugin, theme), text)),
        )
    }
}

fn hex(color: gpui::Hsla) -> String {
    let rgba = gpui::Rgba::from(color);
    let byte = |value: f32| (value.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!(
        "#{:02x}{:02x}{:02x}{:02x}",
        byte(rgba.r),
        byte(rgba.g),
        byte(rgba.b),
        byte(rgba.a)
    )
}

pub fn theme_info(palette: &ThemePalette, dark: bool, revision: u64) -> ThemeInfo {
    let mut tokens: Vec<(String, String)> = palette
        .names()
        .filter_map(|name| palette.get(name).map(|color| (name.to_owned(), hex(color))))
        .collect();
    tokens.sort();
    ThemeInfo {
        dark,
        tokens,
        revision,
    }
}
