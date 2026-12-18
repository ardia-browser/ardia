use std::path::Path;

use ardia_theme::theme_file::parse_theme_file;

use super::manifest::{ManifestV3, ThemeDecl, valid_theme_path};
use crate::plugins::beneath::Folder;

pub const MAX_THEME_BYTES: usize = 256 * 1024;

pub fn label(plugin: &str, theme: &ThemeDecl) -> String {
    format!("{plugin}/{}", theme.path)
}

pub fn read_theme(dir: &Path, plugin: &str, theme: &ThemeDecl) -> Result<String, String> {
    read_theme_path(dir, plugin, &theme.path)
}

pub fn read_theme_path(dir: &Path, plugin: &str, path: &str) -> Result<String, String> {
    let shown = format!("{plugin}/{path}");
    if !valid_theme_path(path) {
        return Err(format!("{shown} isn't a path inside the plugin"));
    }
    let folder = Folder::open_chosen(dir).map_err(|_| format!("{shown} can't be read"))?;
    let bytes = match folder.read_path_bounded(path, MAX_THEME_BYTES) {
        Ok(Some(bytes)) => bytes,
        Ok(None) => return Err(format!("{shown} is missing")),
        Err(error) if error.kind() == std::io::ErrorKind::FileTooLarge => {
            return Err(format!("{shown} is over {} KB", MAX_THEME_BYTES / 1024));
        }
        Err(_) => {
            return Err(format!(
                "{shown} can't be read; it must be a regular file inside the plugin, not a link"
            ));
        }
    };
    String::from_utf8(bytes).map_err(|_| format!("{shown} isn't text"))
}

pub fn check_theme(dir: &Path, plugin: &str, theme: &ThemeDecl) -> Result<String, Vec<String>> {
    let text = read_theme(dir, plugin, theme).map_err(|problem| vec![problem])?;
    check_theme_text(plugin, theme, &text)?;
    Ok(text)
}

pub fn check_theme_text(plugin: &str, theme: &ThemeDecl, text: &str) -> Result<(), Vec<String>> {
    let parsed = parse_theme_file(&label(plugin, theme), text);
    match parsed.roles {
        Some(_) if parsed.problems.is_empty() => Ok(()),
        Some(_) => Err(parsed.problems),
        None if parsed.problems.is_empty() => {
            Err(vec![format!("{} holds no theme", label(plugin, theme))])
        }
        None => Err(parsed.problems),
    }
}

pub fn check_themes(dir: &Path, manifest: &ManifestV3) -> Vec<String> {
    let mut problems: Vec<String> = manifest
        .themes
        .iter()
        .filter_map(|theme| check_theme(dir, &manifest.id, theme).err())
        .flatten()
        .collect();
    if problems.is_empty() {
        problems.extend(super::options::check_option_themes(dir, manifest));
    }
    problems
}
