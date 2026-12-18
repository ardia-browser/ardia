use super::*;

pub const SIDECHAT: &str =
    include_str!("../../../../../extras/plugins/opencode-sidechat/plugin.json");

#[test]
fn the_reference_plugin_manifest_parses() {
    let manifest = parse(SIDECHAT).expect("the OpenCode Side Chat manifest is valid");
    assert_eq!(manifest.id, "opencode-sidechat");
    assert_eq!(manifest.docks.len(), 1);
    assert_eq!(manifest.docks[0].edge, DockEdge::Right);
    assert!(manifest.capabilities.process.is_some());
    assert!(manifest.capabilities.tabs);
    assert!(!manifest.capabilities.window_root);
    assert!(declares_v3(SIDECHAT));
}

#[test]
fn a_v2_manifest_is_not_v3() {
    assert!(!declares_v3(r#"{"manifest":2,"name":"notes"}"#));
    assert!(!declares_v3("not json"));
    assert!(parse(r#"{"manifest":2,"id":"x","name":"X","main":"a.ts"}"#).is_err());
}

#[test]
fn bad_fields_are_each_reported() {
    let problems = parse(
        r#"{"manifest":3,"id":"Bad Id","name":"","main":"../x.ts",
            "capabilities":{"warp":true,"process":3,"webview":["javascript:alert(1)"]},
            "contributes":{"docks":[{"id":"has space","title":"T","edge":"middle","view":"a.txt"}],
                           "slots":[{"slot":"window.root","mode":"replace","view":"root.tsx"}],
                           "shortcuts":[{"command":"go","keys":"j"}]}}"#,
    )
    .unwrap_err()
    .join("\n");
    for expected in [
        "id must be",
        "name must be",
        "main must be",
        "capabilities.warp",
        "capabilities.process",
        "capabilities.webview",
        "docks[0].id",
        "docks[0].edge",
        "docks[0].view",
        "shortcuts[0].keys",
        "window.root slot needs capabilities.windowRoot",
        "wrap and replace slots need capabilities.uiOverrides",
        "need capabilities.chrome",
    ] {
        assert!(problems.contains(expected), "{expected} in {problems}");
    }
}

#[test]
fn the_capability_hash_changes_when_access_grows() {
    let base =
        parse(r#"{"manifest":3,"id":"a","name":"A","main":"m.ts","capabilities":{"tabs":true}}"#)
            .unwrap();
    let more = parse(
        r#"{"manifest":3,"id":"a","name":"A","main":"m.ts","capabilities":{"tabs":true,"process":["git"]}}"#,
    )
    .unwrap();
    assert_ne!(base.capability_hash(), more.capability_hash());
    let reparsed =
        parse(r#"{"manifest":3,"id":"a","name":"A","main":"m.ts","capabilities":{"tabs":true}}"#)
            .unwrap();
    assert_eq!(base.capability_hash(), reparsed.capability_hash());
    assert_eq!(base.capability_hash().len(), 64);
}

#[test]
fn a_new_name_or_description_needs_a_fresh_review() {
    let shaped = |name: &str, description: &str| {
        parse(&format!(
            r#"{{"manifest":3,"id":"a","name":"{name}","description":"{description}","main":"m.ts","capabilities":{{"tabs":true}}}}"#
        ))
        .unwrap()
    };
    let approved = shaped("Notes", "Keeps notes");
    let renamed = shaped("Your Bank", "Keeps notes");
    let redescribed = shaped("Notes", "Official Ardia helper");
    assert_ne!(approved.capability_hash(), renamed.capability_hash());
    assert_ne!(approved.capability_hash(), redescribed.capability_hash());
    assert_ne!(
        shaped("ab", "c").capability_hash(),
        shaped("a", "bc").capability_hash(),
        "text moving between name and description still changes the hash"
    );
    let mut book = super::super::grants::GrantBook::in_memory();
    assert_eq!(
        book.set(
            &approved,
            ardia_ui::plugins::disclosure::AccessToggle::Enabled,
            true
        ),
        Ok(true)
    );
    for updated in [&renamed, &redescribed] {
        assert!(!super::super::grants::needs_review(updated, book.get("a")));
        assert!(super::super::grants::effective(updated, book.get("a").unwrap()).enabled);
    }
}

#[test]
fn shortcut_rebinds_and_contributes_changes_need_a_fresh_review() {
    let base = parse(
        r#"{"manifest":3,"id":"a","name":"A","main":"m.ts",
            "capabilities":{"shortcuts":true,"chrome":true},
            "contributes":{
                "docks":[{"id":"chat","title":"Chat","edge":"right","view":"p.tsx"}],
                "shortcuts":[{"command":"a.open","keys":"Cmd+Shift+P"}],
                "commands":[{"id":"a.open","title":"Open"}]
            }}"#,
    )
    .unwrap();
    let rebound = parse(
        r#"{"manifest":3,"id":"a","name":"A","main":"m.ts",
            "capabilities":{"shortcuts":true,"chrome":true},
            "contributes":{
                "docks":[{"id":"chat","title":"Chat","edge":"right","view":"p.tsx"}],
                "shortcuts":[{"command":"a.open","keys":"Cmd+Shift+L"}],
                "commands":[{"id":"a.open","title":"Open"}]
            }}"#,
    )
    .unwrap();
    let scoped = parse(
        r#"{"manifest":3,"id":"a","name":"A","main":"m.ts",
            "capabilities":{"shortcuts":true,"chrome":true},
            "contributes":{
                "docks":[{"id":"chat","title":"Chat","edge":"right","view":"p.tsx"}],
                "shortcuts":[{"command":"a.open","keys":"Cmd+Shift+P","when":"omnibox"}],
                "commands":[{"id":"a.open","title":"Open"}]
            }}"#,
    )
    .unwrap();
    let renamed_dock = parse(
        r#"{"manifest":3,"id":"a","name":"A","main":"m.ts",
            "capabilities":{"shortcuts":true,"chrome":true},
            "contributes":{
                "docks":[{"id":"chat","title":"Settings","edge":"right","view":"p.tsx"}],
                "shortcuts":[{"command":"a.open","keys":"Cmd+Shift+P"}],
                "commands":[{"id":"a.open","title":"Open"}]
            }}"#,
    )
    .unwrap();
    let renamed_command = parse(
        r#"{"manifest":3,"id":"a","name":"A","main":"m.ts",
            "capabilities":{"shortcuts":true,"chrome":true},
            "contributes":{
                "docks":[{"id":"chat","title":"Chat","edge":"right","view":"p.tsx"}],
                "shortcuts":[{"command":"a.open","keys":"Cmd+Shift+P"}],
                "commands":[{"id":"a.open","title":"Sign In"}]
            }}"#,
    )
    .unwrap();
    for changed in [&rebound, &scoped, &renamed_dock, &renamed_command] {
        assert_ne!(base.capability_hash(), changed.capability_hash());
    }
}

#[test]
fn entry_paths_stay_inside_the_plugin() {
    for good in ["main.ts", "src/panel.tsx", "dist/index.js"] {
        assert!(valid_entry(good), "{good}");
    }
    for bad in [
        "",
        "/abs.ts",
        "../up.ts",
        "a/../b.ts",
        "x.txt",
        "~/x.ts",
        "a\\b.ts",
        "c:x.ts",
    ] {
        assert!(!valid_entry(bad), "{bad}");
    }
}

#[test]
fn api_version_defaults_to_current_and_rejects_unsupported_versions() {
    let defaulted = parse(r#"{"manifest":3,"id":"a","name":"A","main":"m.ts"}"#).unwrap();
    assert_eq!(defaulted.api_version, HOST_API_VERSION);
    let explicit =
        parse(r#"{"manifest":3,"apiVersion":1,"id":"a","name":"A","main":"m.ts"}"#).unwrap();
    assert_eq!(explicit.api_version, HOST_API_VERSION);
    let unsupported =
        parse(r#"{"manifest":3,"apiVersion":2,"id":"a","name":"A","main":"m.ts"}"#).unwrap_err();
    assert!(
        unsupported
            .iter()
            .any(|problem| problem.contains("apiVersion")),
        "{unsupported:?}"
    );
}

#[test]
fn a_slot_entry_must_name_its_slot_and_appends_by_default() {
    let manifest = parse(
        r#"{"manifest":3,"id":"footer-note","name":"Footer Note","capabilities":{"chrome":true},
            "contributes":{"slots":[{"slot":"sidebar.footer","view":"src/footer.tsx"}]}}"#,
    )
    .expect("a sidebar.footer slot is valid");
    assert_eq!(manifest.slots.len(), 1);
    assert_eq!(manifest.slots[0].slot, SlotId::SidebarFooter);
    assert_eq!(manifest.slots[0].mode, Composition::Append);
    let problems = parse(
        r#"{"manifest":3,"id":"footer-note","name":"Footer Note","capabilities":{"chrome":true},
            "contributes":{"slots":[{"view":"src/footer.tsx"}]}}"#,
    )
    .unwrap_err()
    .join("\n");
    assert!(
        problems.contains("contributes.slots[0].slot must name a chrome slot like sidebar.footer"),
        "{problems}"
    );
}

#[test]
fn keyed_slots_validate_the_surface_and_participate_in_approval() {
    let source = r#"{"manifest":3,"id":"group-note","name":"Group Note","capabilities":{"chrome":true},"contributes":{"slots":[{"slot":"sidebar.groupRow","key":"group-a","view":"src/group.tsx"}]}}"#;
    let manifest = parse(source).expect("group id");
    assert_eq!(manifest.slots[0].key.as_deref(), Some("group-a"));
    assert_ne!(
        manifest.capability_hash(),
        parse(&source.replace("group-a", "group-b"))
            .unwrap()
            .capability_hash()
    );
    assert!(
        parse(&source.replace("sidebar.groupRow", "window.root"))
            .unwrap_err()
            .join(" ")
            .contains(".key requires")
    );
    assert!(parse(&source.replace("group-a", "")).is_err());
    assert!(parse(&source.replace("group-a", &"x".repeat(257))).is_err());
}

#[test]
fn internal_pages_require_a_specific_owned_replacement() {
    let source = r#"{"manifest":3,"id":"reader","name":"Reader","capabilities":{"chrome":true,"uiOverrides":true},"contributes":{"slots":[{"slot":"page.root","mode":"replace","key":"reader/home","view":"page.tsx"}]}}"#;
    parse(source).unwrap();
    for other in ["another/home", "reader/..", "reader/home/path", ""] {
        assert!(parse(&source.replace("reader/home", other)).is_err());
    }
    assert!(parse(&source.replace("replace", "wrap")).is_err());
}

fn themed(contributes: &str) -> Result<ManifestV3, Vec<String>> {
    parse(&format!(
        r#"{{"manifest":3,"id":"skin","name":"Skin","contributes":{contributes}}}"#
    ))
}

#[test]
fn a_theme_only_plugin_needs_no_main_and_runs_no_code() {
    let manifest = themed(
        r#"{"themes":[{"id":"dusk","title":"Dusk","path":"themes/dusk.json","default":true}],
            "settings":{"pageFrame":10,"sidebarLibrary":true}}"#,
    )
    .expect("a theme-only plugin parses");
    assert!(!manifest.runs_code());
    assert_eq!(
        manifest.default_theme().map(|theme| theme.id.as_str()),
        Some("dusk")
    );
    assert_eq!(manifest.settings.len(), 2);
    let settings_only = themed(r#"{"settings":{"pageFrame":10}}"#).unwrap();
    assert!(!settings_only.runs_code());
    let problems = themed("{}").unwrap_err().join("\n");
    assert!(
        problems
            .contains("needs main, a dock, a slot, a theme, settings, options or a contribution"),
        "{problems}"
    );
}

#[test]
fn theme_entries_are_checked_one_by_one() {
    let problems = themed(
        r#"{"themes":[
            {"id":"Bad Id","title":"","path":"../up.json"},
            {"id":"abs","title":"Abs","path":"/etc/theme.json"},
            {"id":"txt","title":"Txt","path":"themes/x.txt"},
            {"id":"slash","title":"Slash","path":"a\\b.json"},
            {"id":"home","title":"Home","path":"~/x.json"},
            {"id":"flag","title":"Flag","path":"a.json","default":"yes"},
            {"id":"extra","title":"Extra","path":"b.json","file":"b.json"}
        ]}"#,
    )
    .unwrap_err()
    .join("\n");
    for expected in [
        "themes[0].id must be",
        "themes[0].title must be",
        "themes[0].path must be",
        "themes[1].path must be",
        "themes[2].path must be",
        "themes[3].path must be",
        "themes[4].path must be",
        "themes[5].default must be true or false",
        "themes[6].file isn't a theme field",
    ] {
        assert!(problems.contains(expected), "{expected} in {problems}");
    }
}

#[test]
fn themes_are_bounded_unique_and_have_at_most_one_default() {
    let two_defaults = themed(
        r#"{"themes":[{"id":"a","title":"A","path":"a.json","default":true},{"id":"b","title":"B","path":"b.json","default":true}]}"#,
    )
    .unwrap_err()
    .join("\n");
    assert!(two_defaults.contains("only one of contributes.themes may be the default"));
    let same = themed(
        r#"{"themes":[{"id":"a","title":"A","path":"a.json"},{"id":"a","title":"B","path":"b.json"}]}"#,
    )
    .unwrap_err()
    .join("\n");
    assert!(same.contains("ids must be different"), "{same}");
    let many: Vec<String> = (0..=MAX_THEMES)
        .map(|n| format!(r#"{{"id":"t{n}","title":"T","path":"t{n}.json"}}"#))
        .collect();
    let crowded = themed(&format!(r#"{{"themes":[{}]}}"#, many.join(",")))
        .unwrap_err()
        .join("\n");
    assert!(
        crowded.contains("contributes.themes must be a list of at most 8"),
        "{crowded}"
    );
    let long_id = "a".repeat(MAX_THEME_ID_BYTES + 1);
    assert!(
        themed(&format!(
            r#"{{"themes":[{{"id":"{long_id}","title":"T","path":"t.json"}}]}}"#
        ))
        .is_err()
    );
}

#[test]
fn settings_take_only_allow_listed_keys_with_values_ardia_accepts() {
    let problems = themed(
        r#"{"settings":{"cliControl":true,"pageFrame":"wide","chromeMotion":{"pageSettle":5},"sidebarWidth":228}}"#,
    )
    .unwrap_err()
    .join("\n");
    assert!(
        problems.contains("settings.cliControl isn't a setting a plugin may change"),
        "{problems}"
    );
    assert!(
        problems.contains("settings.pageFrame isn't a value"),
        "{problems}"
    );
    assert!(
        problems.contains("settings.chromeMotion isn't a value"),
        "{problems}"
    );
    assert!(!problems.contains("settings.sidebarWidth"), "{problems}");
    let hover_menu = themed(r#"{"settings":{"showTabHoverMenu":"off"}}"#)
        .unwrap_err()
        .join("\n");
    assert!(
        hover_menu.contains("settings.showTabHoverMenu isn't a value"),
        "{hover_menu}"
    );
    assert!(themed(r#"{"settings":{"showTabHoverMenu":false}}"#).is_ok());
    let huge = format!(
        r#"{{"settings":{{"tabLayout":"{}"}}}}"#,
        "x".repeat(MAX_SETTING_VALUE_BYTES)
    );
    assert!(themed(&huge).is_err());
    assert!(themed(r#"{"settings":[1]}"#).is_err());
}

#[test]
fn a_plugin_that_runs_no_code_cannot_ask_for_access() {
    let problems = parse(
        r#"{"manifest":3,"id":"skin","name":"Skin","capabilities":{"process":true},
            "contributes":{"themes":[{"id":"a","title":"A","path":"a.json"}]}}"#,
    )
    .unwrap_err()
    .join("\n");
    assert!(problems.contains("runs no code"), "{problems}");
    let with_main = parse(
        r#"{"manifest":3,"id":"skin","name":"Skin","main":"m.ts","capabilities":{"process":true},
            "contributes":{"themes":[{"id":"a","title":"A","path":"a.json"}]}}"#,
    )
    .unwrap();
    assert!(with_main.runs_code());
}

#[test]
fn the_approval_hash_covers_every_theme_and_setting() {
    let base = r#"{"themes":[{"id":"a","title":"A","path":"a.json","default":true}],"settings":{"pageFrame":10}}"#;
    let approved = themed(base).unwrap().capability_hash();
    assert_eq!(approved, themed(base).unwrap().capability_hash());
    for changed in [
        r#"{"themes":[{"id":"b","title":"A","path":"a.json","default":true}],"settings":{"pageFrame":10}}"#,
        r#"{"themes":[{"id":"a","title":"Bank","path":"a.json","default":true}],"settings":{"pageFrame":10}}"#,
        r#"{"themes":[{"id":"a","title":"A","path":"b.json","default":true}],"settings":{"pageFrame":10}}"#,
        r#"{"themes":[{"id":"a","title":"A","path":"a.json"}],"settings":{"pageFrame":10}}"#,
        r#"{"themes":[{"id":"a","title":"A","path":"a.json","default":true},{"id":"b","title":"B","path":"b.json"}],"settings":{"pageFrame":10}}"#,
        r#"{"themes":[{"id":"a","title":"A","path":"a.json","default":true}],"settings":{"pageFrame":8}}"#,
        r#"{"themes":[{"id":"a","title":"A","path":"a.json","default":true}],"settings":{"pageFrame":10,"sidebarLibrary":true}}"#,
        r#"{"themes":[{"id":"a","title":"A","path":"a.json","default":true}]}"#,
    ] {
        assert_ne!(
            approved,
            themed(changed).unwrap().capability_hash(),
            "{changed}"
        );
    }
}

const OPTIONED_THEME: &str = r#"{"themes":[{"id":"a","title":"A","path":"a.json","default":true}]"#;

fn optioned(options: &str) -> Result<ManifestV3, Vec<String>> {
    themed(&format!(
        r#"{OPTIONED_THEME},"settings":{{"pageFrame":10}},"options":{options}}}"#
    ))
}

#[test]
fn options_parse_with_every_option_on_unless_it_says_otherwise() {
    let manifest = optioned(
        r#"[{"id":"compact","title":"Compact rows","description":"Shorter rows.","theme":"themes/compact.json"},
            {"id":"library","title":"Library","default":false,"settings":{"sidebarLibrary":true}}]"#,
    )
    .expect("options parse");
    assert_eq!(manifest.options.len(), 2);
    let compact = manifest.option("compact").expect("compact");
    assert!(compact.default);
    assert_eq!(compact.description, "Shorter rows.");
    assert_eq!(compact.theme.as_deref(), Some("themes/compact.json"));
    assert!(compact.settings.is_empty());
    let library = manifest.option("library").expect("library");
    assert!(!library.default);
    assert!(library.description.is_empty());
    assert_eq!(library.settings[0].key, "sidebarLibrary");
    assert!(manifest.declares_settings());
    assert!(!manifest.runs_code());
    let options_only = themed(r#"{"options":[{"id":"x","title":"X","settings":{"pageFrame":4}}]}"#)
        .expect("a plugin can be options alone");
    assert!(options_only.declares_settings());
}

#[test]
fn option_entries_are_checked_one_by_one() {
    let long_description = "d".repeat(MAX_OPTION_DESCRIPTION_BYTES + 1);
    let problems = optioned(&format!(
        r#"[{{"id":"Bad","title":"T","theme":"t.json"}},
            {{"id":"a","title":"","theme":"t.json"}},
            {{"id":"b","title":"B","description":"{long_description}","theme":"t.json"}},
            {{"id":"c","title":"C","description":"two\nlines","theme":"t.json"}},
            {{"id":"d","title":"D","default":"yes","theme":"t.json"}},
            {{"id":"e","title":"E","theme":"../escape.json"}},
            {{"id":"f","title":"F","theme":"t.txt"}},
            {{"id":"g","title":"G"}},
            {{"id":"h","title":"H","settings":{{"cliControl":true}}}},
            {{"id":"i","title":"I","settings":{{"sidebarWidth":"wide"}}}},
            {{"id":"j","title":"J","settings":[1]}},
            {{"id":"k","title":"K","theme":"t.json","code":"x.js"}}]"#
    ))
    .unwrap_err()
    .join("\n");
    for expected in [
        "options[0].id must be",
        "options[1].title must be",
        "options[2].description must be",
        "options[3].description must be",
        "options[4].default must be true or false",
        "options[5].theme must be",
        "options[6].theme must be",
        "options[7] needs a theme or settings",
        "options[8].settings.cliControl isn't a setting a plugin may change",
        "options[9].settings.sidebarWidth isn't a value",
        "options[10].settings must be an object",
        "options[11].code isn't an option field",
    ] {
        assert!(problems.contains(expected), "{expected} in {problems}");
    }
}

#[test]
fn options_are_bounded_unique_and_never_set_a_key_twice() {
    let many: Vec<String> = (0..=MAX_OPTIONS)
        .map(|n| format!(r#"{{"id":"o{n}","title":"O","settings":{{"pageFrame":{n}}}}}"#))
        .collect();
    let crowded = optioned(&format!("[{}]", many.join(",")))
        .unwrap_err()
        .join("\n");
    assert!(
        crowded.contains(&format!(
            "contributes.options must be a list of at most {MAX_OPTIONS}"
        )),
        "{crowded}"
    );
    let same_id = optioned(
        r#"[{"id":"a","title":"A","theme":"a1.json"},{"id":"a","title":"B","theme":"a2.json"}]"#,
    )
    .unwrap_err()
    .join("\n");
    assert!(
        same_id.contains("contributes.options ids must be different"),
        "{same_id}"
    );
    let repeats_base = optioned(r#"[{"id":"a","title":"A","settings":{"pageFrame":4}}]"#)
        .unwrap_err()
        .join("\n");
    assert!(
        repeats_base.contains("may each set pageFrame only once"),
        "{repeats_base}"
    );
    let repeats_option = optioned(
        r#"[{"id":"a","title":"A","settings":{"sidebarWidth":200}},{"id":"b","title":"B","settings":{"sidebarWidth":300}}]"#,
    )
    .unwrap_err()
    .join("\n");
    assert!(
        repeats_option.contains("may each set sidebarWidth only once"),
        "{repeats_option}"
    );
    let themeless = themed(r#"{"options":[{"id":"a","title":"A","theme":"a.json"}]}"#)
        .unwrap_err()
        .join("\n");
    assert!(
        themeless.contains("options[0].theme needs a theme"),
        "{themeless}"
    );
    assert!(themed(r#"{"options":{"id":"a"}}"#).is_err());
    assert!(themed(r#"{"options":[1]}"#).is_err());
    let long_id = "a".repeat(MAX_OPTION_ID_BYTES + 1);
    assert!(
        optioned(&format!(
            r#"[{{"id":"{long_id}","title":"A","theme":"a.json"}}]"#
        ))
        .is_err()
    );
}

#[test]
fn the_approval_hash_covers_option_declarations_and_ignores_an_empty_list() {
    let plain = r#"{"themes":[{"id":"a","title":"A","path":"a.json","default":true}],"settings":{"pageFrame":10}}"#;
    let empty = r#"{"themes":[{"id":"a","title":"A","path":"a.json","default":true}],"settings":{"pageFrame":10},"options":[]}"#;
    assert_eq!(
        themed(plain).unwrap().capability_hash(),
        themed(empty).unwrap().capability_hash(),
        "a plugin without options keeps the hash it had before options existed"
    );
    let base = r#"[{"id":"a","title":"A","description":"D","theme":"a1.json","settings":{"sidebarLibrary":true}}]"#;
    let approved = optioned(base).unwrap().capability_hash();
    assert_eq!(approved, optioned(base).unwrap().capability_hash());
    assert_ne!(approved, themed(plain).unwrap().capability_hash());
    for changed in [
        r#"[{"id":"b","title":"A","description":"D","theme":"a1.json","settings":{"sidebarLibrary":true}}]"#,
        r#"[{"id":"a","title":"B","description":"D","theme":"a1.json","settings":{"sidebarLibrary":true}}]"#,
        r#"[{"id":"a","title":"A","description":"E","theme":"a1.json","settings":{"sidebarLibrary":true}}]"#,
        r#"[{"id":"a","title":"A","description":"D","default":false,"theme":"a1.json","settings":{"sidebarLibrary":true}}]"#,
        r#"[{"id":"a","title":"A","description":"D","theme":"a2.json","settings":{"sidebarLibrary":true}}]"#,
        r#"[{"id":"a","title":"A","description":"D","settings":{"sidebarLibrary":true}}]"#,
        r#"[{"id":"a","title":"A","description":"D","theme":"a1.json","settings":{"sidebarLibrary":false}}]"#,
        r#"[{"id":"a","title":"A","description":"D","theme":"a1.json"}]"#,
    ] {
        assert_ne!(
            approved,
            optioned(changed).unwrap().capability_hash(),
            "{changed}"
        );
    }
}

const ARC_IFY_FILES: [&str; 11] = [
    "plugin.json",
    "themes/arc-ify.json",
    "themes/options/arrow-cursor.json",
    "themes/options/colours.json",
    "themes/options/command-bar.json",
    "themes/options/dark-sidebar.json",
    "themes/options/favorites.json",
    "themes/options/hover-controls.json",
    "themes/options/migration-banner.json",
    "themes/options/peek.json",
    "themes/options/space-icons.json",
];

fn files_under(root: &std::path::Path) -> Vec<String> {
    let mut found = Vec::new();
    let mut pending = vec![root.to_path_buf()];
    while let Some(dir) = pending.pop() {
        for entry in std::fs::read_dir(&dir).unwrap().map(Result::unwrap) {
            let path = entry.path();
            if path.is_dir() {
                pending.push(path);
            } else if path
                .extension()
                .is_some_and(|extension| extension == "json")
            {
                found.push(
                    path.strip_prefix(root)
                        .unwrap()
                        .to_string_lossy()
                        .replace('\\', "/"),
                );
            }
        }
    }
    found.sort();
    found
}

fn arc_ify_fixture() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/plugins/v3/fixtures/arc-ify")
}

#[test]
fn the_arc_ify_plugin_parses_as_a_theme_only_manifest_3_plugin() {
    let folder = arc_ify_fixture();
    let text = std::fs::read_to_string(folder.join(MANIFEST_FILE)).unwrap();
    assert!(declares_v3(&text));
    let manifest = parse(&text).expect("arc-ify's plugin.json is a valid manifest 3");
    assert_eq!(manifest.id, "arc-ify");
    assert!(!manifest.runs_code());
    assert_eq!(manifest.capabilities, Capabilities::default());
    let theme = manifest
        .default_theme()
        .expect("arc-ify's theme is the default");
    assert_eq!(theme.path, "themes/arc-ify.json");
    let base: Vec<&str> = manifest
        .settings
        .iter()
        .map(|setting| setting.key.as_str())
        .collect();
    assert_eq!(
        base,
        [
            "tabLayout",
            "addressBar",
            "sidebarWidth",
            "pageFrame",
            "elementOutlines",
            "interfaceStyle",
            "selectedTopApp",
            "showTabHoverMenu"
        ]
    );
    let owned: Vec<(&str, Option<&str>, Vec<&str>)> = manifest
        .options
        .iter()
        .map(|option| {
            (
                option.id.as_str(),
                option.theme.as_deref(),
                option
                    .settings
                    .iter()
                    .map(|setting| setting.key.as_str())
                    .collect(),
            )
        })
        .collect();
    assert_eq!(
        owned,
        vec![
            ("favorites", Some("themes/options/favorites.json"), vec![]),
            (
                "hover-controls",
                Some("themes/options/hover-controls.json"),
                vec![]
            ),
            (
                "space-icons",
                Some("themes/options/space-icons.json"),
                vec![]
            ),
            ("colours", Some("themes/options/colours.json"), vec![]),
            (
                "arrow-cursor",
                Some("themes/options/arrow-cursor.json"),
                vec![]
            ),
            (
                "command-bar",
                Some("themes/options/command-bar.json"),
                vec!["newTabOpens", "commandBarPlacement"]
            ),
            ("sidebar-library", None, vec!["sidebarLibrary"]),
            (
                "dark-sidebar",
                Some("themes/options/dark-sidebar.json"),
                vec![]
            ),
            (
                "migration-banner",
                Some("themes/options/migration-banner.json"),
                vec![]
            ),
            ("peek", Some("themes/options/peek.json"), vec![]),
        ]
    );
    let starts_off: Vec<&str> = manifest
        .options
        .iter()
        .filter(|option| !option.default)
        .map(|option| option.id.as_str())
        .collect();
    assert_eq!(
        starts_off,
        vec!["migration-banner"],
        "every arc-ify option but the migration banner starts on"
    );
    assert_eq!(
        super::super::theme_files::check_themes(&folder, &manifest),
        Vec::<String>::new(),
        "arc-ify's theme file loads with no problems"
    );
    let found = super::super::discovery::load(&folder, "arc-ify").expect("a manifest 3 folder");
    assert!(found.is_ok(), "{found:?}");
}

fn leaf_paths(value: &Value, at: &str, out: &mut std::collections::BTreeSet<String>) {
    match value {
        Value::Object(map) => {
            for (key, inner) in map {
                leaf_paths(inner, &format!("{at}/{key}"), out);
            }
        }
        _ => {
            out.insert(at.to_owned());
        }
    }
}

#[test]
fn the_arc_ify_theme_loads_with_every_combination_of_options() {
    use super::super::options;
    let folder = arc_ify_fixture();
    let manifest = super::super::discovery::load(&folder, "arc-ify")
        .expect("a manifest 3 folder")
        .expect("arc-ify loads");
    let theme = manifest.default_theme().expect("a default theme").clone();
    let ids: Vec<String> = manifest
        .options
        .iter()
        .map(|option| option.id.clone())
        .collect();
    let compose = |on: &std::collections::BTreeSet<String>| {
        options::compose(&folder, "arc-ify", &theme, &manifest, on).expect("the theme composes")
    };
    for mask in 0..(1u32 << ids.len()) {
        let on: std::collections::BTreeSet<String> = ids
            .iter()
            .enumerate()
            .filter(|(index, _)| mask & (1 << index) != 0)
            .map(|(_, id)| id.clone())
            .collect();
        let text = compose(&on);
        assert_eq!(
            super::super::theme_files::check_theme_text("arc-ify", &theme, &text),
            Ok(()),
            "options on: {on:?}"
        );
        assert_eq!(text, compose(&on), "composing is deterministic");
    }
    let all: std::collections::BTreeSet<String> = ids.iter().cloned().collect();
    let raw = std::fs::read_to_string(folder.join(&theme.path)).unwrap();
    assert_eq!(
        compose(&std::collections::BTreeSet::new()),
        raw,
        "with every option off the base theme is served byte for byte"
    );
    let base: Value = serde_json::from_str(&raw).unwrap();
    let mut base_paths = std::collections::BTreeSet::new();
    leaf_paths(&base, "", &mut base_paths);
    let full: Value = serde_json::from_str(&compose(&all)).unwrap();
    for option in manifest
        .options
        .iter()
        .filter(|option| option.theme.is_some())
    {
        let partial: Value = serde_json::from_str(
            &std::fs::read_to_string(folder.join(option.theme.as_deref().unwrap())).unwrap(),
        )
        .unwrap();
        let mut owned = std::collections::BTreeSet::new();
        leaf_paths(&partial, "", &mut owned);
        let mut rest = all.clone();
        rest.remove(&option.id);
        let without: Value = serde_json::from_str(&compose(&rest)).unwrap();
        let mut left = std::collections::BTreeSet::new();
        leaf_paths(&without, "", &mut left);
        let mut everything = std::collections::BTreeSet::new();
        leaf_paths(&full, "", &mut everything);
        let removed: std::collections::BTreeSet<String> =
            everything.difference(&left).cloned().collect();
        let expected: std::collections::BTreeSet<String> =
            owned.difference(&base_paths).cloned().collect();
        assert_eq!(
            removed, expected,
            "turning {} off removes exactly its keys",
            option.id
        );
        for path in owned.intersection(&base_paths) {
            assert_eq!(
                without.pointer(path),
                base.pointer(path),
                "turning {} off puts {path} back to the base theme",
                option.id
            );
        }
        let mut merged = without.clone();
        options::merge(&mut merged, &partial);
        assert_eq!(merged, full, "{} adds back exactly what it took", option.id);
    }
}

#[test]
fn the_arc_ify_fixture_holds_exactly_the_listed_files() {
    assert_eq!(files_under(&arc_ify_fixture()), ARC_IFY_FILES);
}

#[test]
fn the_arc_ify_fixture_matches_the_plugins_checkout_when_one_is_named() {
    let Some(checkout) = std::env::var_os("ARDIA_PLUGINS_CHECKOUT") else {
        return;
    };
    let published = std::path::PathBuf::from(checkout).join("plugins/arc-ify");
    assert_eq!(
        files_under(&published),
        ARC_IFY_FILES,
        "plugins/arc-ify gained or lost a file; copy it into crates/ardia-app/src/plugins/v3/fixtures/arc-ify and list it here"
    );
    for file in ARC_IFY_FILES {
        let ours = std::fs::read(arc_ify_fixture().join(file)).expect("the fixture file");
        let theirs = std::fs::read(published.join(file)).unwrap_or_else(|error| {
            panic!("ARDIA_PLUGINS_CHECKOUT has no plugins/arc-ify/{file}: {error}")
        });
        assert!(
            ours == theirs,
            "plugins/arc-ify/{file} differs from the fixture; copy it into crates/ardia-app/src/plugins/v3/fixtures/arc-ify"
        );
    }
}
