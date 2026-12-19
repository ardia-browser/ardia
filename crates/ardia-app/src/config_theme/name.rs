use serde_json::Value;

use super::CONFIG_FILE;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ThemeName {
    Own,
    File(String),
    Plugin { plugin: String, id: String },
}

impl ThemeName {
    pub(super) fn key(&self) -> String {
        match self {
            ThemeName::Own => String::new(),
            ThemeName::File(name) => name.clone(),
            ThemeName::Plugin { plugin, id } => format!("plugin:{plugin}/{id}"),
        }
    }
}

fn file_name(name: &str) -> bool {
    let mut chars = name.chars();
    chars
        .next()
        .is_some_and(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-')
}

fn plugin_key(name: &str) -> Option<ThemeName> {
    let (plugin, id) = name.strip_prefix("plugin:")?.split_once('/')?;
    let valid = |part: &str| {
        (1..=crate::plugins::v3::manifest::MAX_THEME_ID_BYTES).contains(&part.len())
            && crate::plugins::v3::manifest::valid_id(part)
    };
    (valid(plugin) && valid(id)).then(|| ThemeName::Plugin {
        plugin: plugin.to_owned(),
        id: id.to_owned(),
    })
}

pub fn theme_name(value: Option<&Value>) -> Result<ThemeName, String> {
    match value {
        None | Some(Value::Null) => Ok(ThemeName::Own),
        Some(Value::String(name)) if name.starts_with("plugin:") => {
            plugin_key(name).ok_or_else(|| {
                format!(
                    "{CONFIG_FILE}: theme {name} isn't a plugin theme; use plugin:<plugin id>/<theme id>, set theme to null or choose a file under themes/"
                )
            })
        }
        Some(Value::String(name)) => file_name(name)
            .then(|| ThemeName::File(name.clone()))
            .ok_or_else(|| format!("{CONFIG_FILE}: theme {name} isn't a theme name")),
        Some(_) => Err(format!("{CONFIG_FILE}: theme must be a theme name or null")),
    }
}
