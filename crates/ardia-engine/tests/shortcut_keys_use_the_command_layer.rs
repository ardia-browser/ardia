use std::fs;
use std::path::{Path, PathBuf};

const NATIVE_SOURCE_FOLDERS: [&str; 3] = [
    "crates/ardia-engine/src/macos",
    "engine/ardiacore/src/ardia/core",
    "engine/chromium/src/chrome/browser/ardia",
];

const COMMAND_LAYER_HELPERS: [&str; 2] = [
    "crates/ardia-engine/src/macos/shortcut_characters.mm",
    "engine/ardiacore/src/ardia/core/ac_extension_shortcuts.mm",
];

const NATIVE_EXTENSIONS: [&str; 4] = ["m", "mm", "cc", "h"];

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn native_sources(dir: &Path, found: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            native_sources(&path, found);
        } else if path
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| NATIVE_EXTENSIONS.contains(&ext))
        {
            found.push(path);
        }
    }
}

fn reads_the_layouts_own_letters(line: &str) -> bool {
    line.contains(".charactersIgnoringModifiers") || line.contains(" charactersIgnoringModifiers]")
}

fn source(relative: &str) -> String {
    fs::read_to_string(repo().join(relative)).unwrap_or_else(|error| panic!("{relative}: {error}"))
}

fn block<'a>(text: &'a str, start: &str) -> &'a str {
    let from = text
        .find(start)
        .unwrap_or_else(|| panic!("{start} is missing"));
    let length = text[from..].find("\n}\n").expect("the block ends");
    &text[from..from + length]
}

#[test]
fn no_mac_shortcut_matcher_reads_the_layouts_own_letters() {
    let repo = repo();
    let mut offenders = Vec::new();
    for folder in NATIVE_SOURCE_FOLDERS {
        let mut files = Vec::new();
        native_sources(&repo.join(folder), &mut files);
        files.sort();
        for file in files {
            let relative = file
                .strip_prefix(&repo)
                .unwrap_or(&file)
                .to_string_lossy()
                .replace('\\', "/");
            if COMMAND_LAYER_HELPERS.contains(&relative.as_str()) {
                continue;
            }
            let Ok(text) = fs::read_to_string(&file) else {
                continue;
            };
            for (index, line) in text.lines().enumerate() {
                if reads_the_layouts_own_letters(line) {
                    offenders.push(format!("{relative}:{}: {}", index + 1, line.trim()));
                }
            }
        }
    }
    assert!(
        offenders.is_empty(),
        "NSEvent.charactersIgnoringModifiers is Cyrillic on the Russian layout, so it never matches a Latin shortcut. Read keys through ardia_shortcut::Characters (the bridge) or ardiacore::ShortcutCharacters (ArdiaCore):\n{}",
        offenders.join("\n")
    );
}

#[test]
fn the_bridge_and_the_menu_match_shortcuts_through_the_command_layer() {
    let bridge = source("crates/ardia-engine/src/macos/bridge.mm");
    assert!(
        block(&bridge, "NSDictionary *KeyEventDict(NSEvent *event) {")
            .contains("ardia_shortcut::Characters(event)")
    );
    assert!(bridge.contains("[ardia_shortcut::Characters(event) isEqualToString:@\"w\"]"));
    let menu = source("engine/ardiacore/src/ardia/core/ac_browser_window_keyboard.mm");
    assert!(menu.contains("ShortcutCharacters(ns_event)"));
}

#[test]
fn the_bridge_builds_and_links_what_reads_the_command_layer() {
    let build = source("crates/ardia-engine/build.rs");
    assert!(build.contains(".file(bridge_dir.join(\"shortcut_characters.mm\"))"));
    assert!(build.contains("\"Carbon\","));
}
