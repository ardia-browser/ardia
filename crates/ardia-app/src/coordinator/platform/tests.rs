use crate::coordinator::{CoordinatorConfig, ShellEffect, tests::unstarted_app_with};

#[test]
fn booting_applies_the_app_icon_only_when_a_saved_pick_changes_it() {
    fn boot_applies_app_icon(saved: Option<&str>) -> bool {
        let _scope = crate::control_scope::ControlScope::isolated();
        let dir = tempfile::tempdir().expect("dir");
        if let Some(icon) = saved {
            std::fs::write(
                dir.path().join("app-icon.json"),
                serde_json::json!({ "icon": icon }).to_string(),
            )
            .expect("saved icon");
        }
        let (app, _mock) = unstarted_app_with(
            "app-icon-boot",
            CoordinatorConfig {
                data_dir: Some(dir.path().to_path_buf()),
                ..CoordinatorConfig::default()
            },
        );
        app.start();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        assert!(crate::app_icon_choice::loaded_by(deadline));
        app.take_effects().iter().any(|effect| {
            matches!(
                effect,
                ShellEffect::Platform(crate::shell::PlatformEffect::ApplyAppIcon)
            )
        })
    }

    assert!(!boot_applies_app_icon(None));
    assert!(!boot_applies_app_icon(Some("default")));
    assert!(!boot_applies_app_icon(Some("not-an-icon")));
    assert!(boot_applies_app_icon(Some("plum-flat")));
}

#[test]
fn a_new_profile_color_or_disabling_tint_updates_the_windows_icon_once() {
    use ardia_state::Action;
    use ardia_state::actions::ProfilePatch;
    use ardia_state::settings::SettingsPatch;

    let _scope = crate::control_scope::ControlScope::isolated();
    let (app, _mock) = unstarted_app_with("icon-theme", CoordinatorConfig::default());
    let updates = || {
        app.take_effects()
            .iter()
            .filter(|effect| {
                matches!(
                    effect,
                    ShellEffect::Platform(crate::shell::PlatformEffect::ApplyAppIcon)
                )
            })
            .count()
    };
    let expected = usize::from(ardia_platform::OsKind::current().is_windows());
    let profile = app.store().snapshot().last_active_profile();
    for color in [
        ardia_theme::ProfileColor::Green,
        ardia_theme::ProfileColor::Plum,
    ] {
        app.store()
            .dispatch(Action::UpdateProfile {
                profile: profile.clone(),
                patch: ProfilePatch {
                    color: Some(color),
                    ..Default::default()
                },
            })
            .unwrap();
        app.sync_app_icon_theme();
        app.sync_app_icon_theme();
        assert_eq!(updates(), expected);
    }
    app.store()
        .dispatch(Action::UpdateSettings {
            patch: SettingsPatch::new().set("appIconTintWithTheme", false),
            from_sync: false,
        })
        .unwrap();
    app.sync_app_icon_theme();
    assert_eq!(updates(), expected);
}
