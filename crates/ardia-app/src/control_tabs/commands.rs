use serde_json::{Value, json};

const UNTITLED_IN_OLD_CATALOG: [&str; 5] = [
    "setAppearance",
    "setTabLayout",
    "selectTab",
    "setBookmarksBar",
    "sortTabs",
];

pub fn commands_listing() -> Value {
    use ardia_state::commands::{COMMANDS, Scope};
    Value::Array(
        COMMANDS
            .iter()
            .filter(|spec| {
                crate::control_methods::catalog_command(spec.command.id()).is_some()
                    && crate::control_methods::decision(spec.command)
                        == crate::control_methods::Decision::Run
            })
            .map(|spec| {
                let variants: Option<Vec<&str>> = (!spec.variants.is_empty())
                    .then(|| spec.variants.iter().map(|v| v.arg).collect());
                json!({
                    "id": spec.command.id(),
                    "title": if UNTITLED_IN_OLD_CATALOG.contains(&spec.command.id()) { spec.command.id() } else { spec.title },
                    "scope": match spec.scope {
                        Scope::App => Value::Null,
                        Scope::Window => json!("window"),
                        Scope::Page => json!("page"),
                    },
                    "variants": variants,
                })
            })
            .collect(),
    )
}

pub fn commands_listing_with(plugins: &[crate::plugins::v3::commands::Declared]) -> Value {
    let mut listed = commands_listing();
    if let Value::Array(rows) = &mut listed {
        rows.extend(plugins.iter().map(|declared| {
            let shared = plugins
                .iter()
                .filter(|other| other.command == declared.command)
                .count()
                > 1
                || crate::control_methods::catalog_command(&declared.command).is_some();
            let id = if shared {
                crate::plugins::v3::commands::qualified(&declared.plugin, &declared.command)
            } else {
                declared.command.clone()
            };
            json!({
                "id": id,
                "title": declared.title,
                "scope": Value::Null,
                "variants": Value::Null,
                "plugin": declared.plugin,
            })
        }));
    }
    listed
}
