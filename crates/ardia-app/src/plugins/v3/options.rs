use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use serde_json::Value;

use super::manifest::{ManifestV3, OptionDecl, SettingDecl, ThemeDecl};
use super::theme_files as themes;

pub type Choices = BTreeMap<String, bool>;

pub fn enabled(manifest: &ManifestV3, choices: Option<&Choices>) -> BTreeSet<String> {
    manifest
        .options
        .iter()
        .filter(|option| {
            choices
                .and_then(|choices| choices.get(&option.id))
                .copied()
                .unwrap_or(option.default)
        })
        .map(|option| option.id.clone())
        .collect()
}

pub fn wanted_settings(manifest: &ManifestV3, on: &BTreeSet<String>) -> Vec<SettingDecl> {
    manifest
        .settings
        .iter()
        .chain(
            manifest
                .options
                .iter()
                .filter(|option| on.contains(&option.id))
                .flat_map(|option| option.settings.iter()),
        )
        .cloned()
        .collect()
}

pub fn changed_keys(before: &[SettingDecl], after: &[SettingDecl]) -> BTreeSet<String> {
    let value_of = |list: &[SettingDecl], key: &str| {
        list.iter()
            .find(|setting| setting.key == key)
            .map(|setting| setting.value.clone())
    };
    before
        .iter()
        .chain(after.iter())
        .map(|setting| setting.key.as_str())
        .filter(|key| value_of(before, key) != value_of(after, key))
        .map(str::to_owned)
        .collect()
}

pub fn themed<'a>(
    manifest: &'a ManifestV3,
    on: &'a BTreeSet<String>,
) -> impl Iterator<Item = (&'a OptionDecl, &'a str)> + 'a {
    manifest.options.iter().filter_map(move |option| {
        let path = option.theme.as_deref()?;
        on.contains(&option.id).then_some((option, path))
    })
}

pub fn theme_signature(manifest: &ManifestV3, on: &BTreeSet<String>) -> String {
    themed(manifest, on)
        .map(|(option, _)| option.id.as_str())
        .collect::<Vec<_>>()
        .join(",")
}

pub fn merge(base: &mut Value, over: &Value) {
    match (base, over) {
        (Value::Object(base), Value::Object(over)) => {
            for (key, value) in over {
                match base.get_mut(key) {
                    Some(slot) => merge(slot, value),
                    None => {
                        base.insert(key.clone(), value.clone());
                    }
                }
            }
        }
        (slot, over) => *slot = over.clone(),
    }
}

fn partial(dir: &Path, plugin: &str, path: &str) -> Result<Value, String> {
    let text = themes::read_theme_path(dir, plugin, path)?;
    match serde_json::from_str::<Value>(&text) {
        Ok(value @ Value::Object(_)) => Ok(value),
        Ok(_) => Err(format!("{plugin}/{path} must be a JSON object")),
        Err(error) => Err(format!("{plugin}/{path} isn't valid JSON ({error})")),
    }
}

pub fn merged_text<'a>(
    base: String,
    partials: impl IntoIterator<Item = &'a Value>,
) -> Result<String, String> {
    let mut partials = partials.into_iter().peekable();
    if partials.peek().is_none() {
        return Ok(base);
    }
    let Ok(mut merged) = serde_json::from_str::<Value>(&base) else {
        return Ok(base);
    };
    for over in partials {
        merge(&mut merged, over);
    }
    serde_json::to_string_pretty(&merged).map_err(|error| error.to_string())
}

pub fn compose(
    dir: &Path,
    plugin: &str,
    theme: &ThemeDecl,
    manifest: &ManifestV3,
    on: &BTreeSet<String>,
) -> Result<String, String> {
    let base = themes::read_theme(dir, plugin, theme)?;
    let partials = themed(manifest, on)
        .map(|(_, path)| partial(dir, plugin, path))
        .collect::<Result<Vec<Value>, String>>()?;
    merged_text(base, &partials)
}

pub fn check_option_themes(dir: &Path, manifest: &ManifestV3) -> Vec<String> {
    let mut problems = Vec::new();
    for option in &manifest.options {
        let Some(path) = option.theme.as_deref() else {
            continue;
        };
        let over = match partial(dir, &manifest.id, path) {
            Ok(over) => over,
            Err(problem) => {
                problems.push(problem);
                continue;
            }
        };
        for theme in &manifest.themes {
            let checked = themes::read_theme(dir, &manifest.id, theme)
                .map_err(|problem| vec![problem])
                .and_then(|base| merged_text(base, [&over]).map_err(|problem| vec![problem]))
                .and_then(|text| {
                    let shown = ThemeDecl {
                        path: path.to_owned(),
                        ..theme.clone()
                    };
                    themes::check_theme_text(&manifest.id, &shown, &text)
                });
            if let Err(found) = checked {
                problems.extend(found);
            }
        }
    }
    problems
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn manifest() -> ManifestV3 {
        super::super::manifest::parse(
            &json!({
                "manifest": 3,
                "id": "skin",
                "name": "Skin",
                "contributes": {
                    "themes": [{ "id": "look", "title": "Look", "path": "look.json" }],
                    "settings": { "pageFrame": 10 },
                    "options": [
                        { "id": "first", "title": "First", "theme": "first.json", "settings": { "sidebarWidth": 228 } },
                        { "id": "second", "title": "Second", "theme": "second.json" },
                        { "id": "quiet", "title": "Quiet", "default": false, "settings": { "sidebarLibrary": true } }
                    ]
                }
            })
            .to_string(),
        )
        .expect("the manifest parses")
    }

    fn set(ids: &[&str]) -> BTreeSet<String> {
        ids.iter().map(|id| (*id).to_owned()).collect()
    }

    #[test]
    fn options_follow_their_default_until_the_user_chooses() {
        let manifest = manifest();
        assert_eq!(enabled(&manifest, None), set(&["first", "second"]));
        let choices: Choices = [("first".to_owned(), false), ("quiet".to_owned(), true)].into();
        assert_eq!(
            enabled(&manifest, Some(&choices)),
            set(&["quiet", "second"])
        );
        let stale: Choices = [("gone".to_owned(), true)].into();
        assert_eq!(enabled(&manifest, Some(&stale)), set(&["first", "second"]));
    }

    #[test]
    fn wanted_settings_add_each_option_that_is_on_after_the_plugins_own() {
        let manifest = manifest();
        let keys = |on: &[&str]| -> Vec<String> {
            wanted_settings(&manifest, &set(on))
                .into_iter()
                .map(|setting| setting.key)
                .collect()
        };
        assert_eq!(keys(&[]), ["pageFrame"]);
        assert_eq!(
            keys(&["first", "quiet"]),
            ["pageFrame", "sidebarWidth", "sidebarLibrary"]
        );
        let before = wanted_settings(&manifest, &set(&["first", "second"]));
        let after = wanted_settings(&manifest, &set(&["second", "quiet"]));
        assert_eq!(
            changed_keys(&before, &after),
            set(&["sidebarLibrary", "sidebarWidth"])
        );
        assert!(changed_keys(&before, &before).is_empty());
        assert_eq!(
            theme_signature(&manifest, &set(&["second", "quiet", "first"])),
            "first,second"
        );
    }

    #[test]
    fn merging_overrides_leaves_replaces_lists_and_keeps_declared_order() {
        let base = json!({ "light": { "a": "#000", "b": "#111" }, "layout": { "hide": ["x", "y"] }, "metrics": { "r": { "row": 4 } } });
        let first = json!({ "light": { "a": "#222" }, "layout": { "hide": ["z"] }, "metrics": { "r": { "pinned": 8 } } });
        let second = json!({ "light": { "a": "#333", "c": "#444" }, "metrics": { "r": 6 } });
        let text = merged_text(base.to_string(), [&first, &second]).unwrap();
        let merged: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(
            merged,
            json!({ "light": { "a": "#333", "b": "#111", "c": "#444" }, "layout": { "hide": ["z"] }, "metrics": { "r": 6 } })
        );
        let reversed: Value =
            serde_json::from_str(&merged_text(base.to_string(), [&second, &first]).unwrap())
                .unwrap();
        assert_eq!(
            reversed["light"]["a"],
            json!("#222"),
            "the later option wins"
        );
        assert_eq!(reversed["metrics"]["r"], json!({ "pinned": 8 }));
        assert_eq!(
            text,
            merged_text(base.to_string(), [&first, &second]).unwrap()
        );
        let raw = "{ \"light\": {} }\n".to_owned();
        assert_eq!(
            merged_text(raw.clone(), []).unwrap(),
            raw,
            "no partial means the file as written"
        );
        assert_eq!(
            merged_text("not json".to_owned(), [&first]).unwrap(),
            "not json",
            "a broken base is left for the theme loader to report"
        );
    }

    #[test]
    fn partial_theme_files_are_bounded_objects_inside_the_plugin() {
        let dir = tempfile::tempdir().unwrap();
        let manifest = manifest();
        let look = r##"{"light":{"toastFill":"#445566"},"dark":{"toastFill":"#112233"}}"##;
        std::fs::write(dir.path().join("look.json"), look).unwrap();
        std::fs::write(
            dir.path().join("first.json"),
            r#"{"metrics":{"rowHeight":36}}"#,
        )
        .unwrap();
        std::fs::write(dir.path().join("second.json"), "{}").unwrap();
        assert!(check_option_themes(dir.path(), &manifest).is_empty());
        let theme = &manifest.themes[0];
        let composed = compose(dir.path(), "skin", theme, &manifest, &set(&["first"])).unwrap();
        assert_eq!(
            serde_json::from_str::<Value>(&composed).unwrap()["metrics"]["rowHeight"],
            json!(36)
        );
        assert_eq!(
            compose(dir.path(), "skin", theme, &manifest, &set(&[])).unwrap(),
            look
        );

        let refused = |file: &str, text: &[u8], expected: &str| {
            std::fs::write(dir.path().join(file), text).unwrap();
            let problems = check_option_themes(dir.path(), &manifest).join("\n");
            assert!(problems.contains(expected), "{expected} in {problems}");
            let unreadable = !expected.ends_with(".json");
            let composed = compose(
                dir.path(),
                "skin",
                theme,
                &manifest,
                &set(&["first", "second"]),
            );
            assert_eq!(composed.is_err(), unreadable, "{expected}");
            std::fs::write(dir.path().join(file), "{}").unwrap();
        };
        refused("second.json", b"[1]", "must be a JSON object");
        refused("second.json", b"{", "isn't valid JSON");
        refused("second.json", b"\xff\xfe", "isn't text");
        refused(
            "second.json",
            &vec![b' '; themes::MAX_THEME_BYTES + 1],
            "over 256 KB",
        );
        refused(
            "second.json",
            br#"{"metrics":{"rowHeight":"tall"}}"#,
            "second.json",
        );
        std::fs::remove_file(dir.path().join("second.json")).unwrap();
        assert!(
            check_option_themes(dir.path(), &manifest)
                .join("\n")
                .contains("missing")
        );
        #[cfg(unix)]
        {
            let outside = tempfile::tempdir().unwrap();
            std::fs::write(outside.path().join("second.json"), "{}").unwrap();
            std::os::unix::fs::symlink(
                outside.path().join("second.json"),
                dir.path().join("second.json"),
            )
            .unwrap();
            assert!(
                check_option_themes(dir.path(), &manifest)
                    .join("\n")
                    .contains("not a link")
            );
        }
    }
}
