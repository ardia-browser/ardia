use crate::bundle_icon::*;

#[test]
fn a_bare_flag_repair_clears_only_the_flag_and_never_while_an_icon_file_exists() {
    let dir = tempfile::tempdir().unwrap();
    let bundle = dir.path().join("Bare.app");
    std::fs::create_dir_all(&bundle).unwrap();
    set_custom_icon_flag(&bundle).unwrap();
    std::fs::write(custom_icon_path(&bundle), []).unwrap();
    assert!(!clear_bare_custom_icon_flag(&bundle));
    assert!(has_custom_icon_flag(&bundle));
    assert!(has_custom_icon(&bundle));
    std::fs::remove_file(custom_icon_path(&bundle)).unwrap();
    assert!(clear_bare_custom_icon_flag(&bundle));
    assert!(!has_custom_icon_flag(&bundle));
    assert!(clear_bare_custom_icon_flag(&bundle));
}

#[test]
fn a_bare_flag_that_cant_be_read_is_never_reported_cleared() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let sealed = dir.path().join("Sealed");
    let bundle = sealed.join("Bare.app");
    std::fs::create_dir_all(&bundle).unwrap();
    set_custom_icon_flag(&bundle).unwrap();
    std::fs::set_permissions(&sealed, std::fs::Permissions::from_mode(0o000)).unwrap();
    let cleared = clear_bare_custom_icon_flag(&bundle);
    std::fs::set_permissions(&sealed, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert!(!cleared);
    assert!(has_custom_icon_flag(&bundle));
}

#[test]
fn a_custom_icon_flag_without_its_icon_file_is_damaged() {
    let dir = tempfile::tempdir().unwrap();
    let bundle = dir.path().join("Flagged.app");
    std::fs::create_dir_all(&bundle).unwrap();
    let decodes = |_: &[u8]| true;
    assert_eq!(probe_icon(&bundle, decodes), IconProbe::None);
    assert!(!has_custom_icon_flag(&bundle));
    set_custom_icon_flag(&bundle).unwrap();
    assert!(has_custom_icon_flag(&bundle));
    assert_eq!(probe_icon(&bundle, decodes), IconProbe::BareFlag);
    assert_eq!(disk_of_probe(&IconProbe::BareFlag, &[]), Disk::Damaged);
    std::fs::write(custom_icon_path(&bundle), []).unwrap();
    assert_eq!(probe_icon(&bundle, decodes), IconProbe::Damaged);
}

#[test]
fn an_icon_fork_that_cant_be_read_is_someone_elses() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let bundle = dir.path().join("Locked.app");
    std::fs::create_dir_all(&bundle).unwrap();
    let icon = custom_icon_path(&bundle);
    std::fs::write(&icon, []).unwrap();
    let mut fork = icon.clone().into_os_string();
    fork.push("/..namedfork/rsrc");
    std::fs::write(fork, b"....icnsGOOD....").unwrap();
    std::fs::set_permissions(&icon, std::fs::Permissions::from_mode(0o000)).unwrap();
    let probed = probe_icon(&bundle, |_| true);
    let identity = icon_identity(&bundle);
    std::fs::set_permissions(&icon, std::fs::Permissions::from_mode(0o644)).unwrap();
    assert_eq!(probed, IconProbe::Unreadable);
    assert!(matches!(identity, IconIdentity::Known(_)));
    assert_eq!(
        foreign_seen(&probed, &disk_of_probe(&probed, &[]), identity),
        Some(UNREADABLE_ICON.into())
    );
    assert_eq!(
        step("plum", &disk_of_probe(&probed, &[]), false),
        Step::Keep
    );
    assert_eq!(
        step("default", &disk_of_probe(&probed, &[]), false),
        Step::Keep
    );
}

#[test]
fn the_probe_tells_damaged_forks_from_icons() {
    let dir = tempfile::tempdir().unwrap();
    let decodes = |icns: &[u8]| icns.starts_with(b"icnsGOOD");
    let with_fork = |name: &str, fork: Option<&[u8]>| {
        let bundle = dir.path().join(name);
        std::fs::create_dir_all(&bundle).unwrap();
        let icon = custom_icon_path(&bundle);
        std::fs::write(&icon, []).unwrap();
        if let Some(fork) = fork {
            let mut path = icon.into_os_string();
            path.push("/..namedfork/rsrc");
            std::fs::write(path, fork).unwrap();
        }
        probe_icon(&bundle, decodes)
    };
    let mut empty_map = vec![0u8; 286];
    empty_map[0..4].copy_from_slice(&256u32.to_be_bytes());
    empty_map[4..8].copy_from_slice(&256u32.to_be_bytes());
    empty_map[12..16].copy_from_slice(&30u32.to_be_bytes());
    assert_eq!(with_fork("NoFork.app", None), IconProbe::Damaged);
    assert_eq!(
        with_fork("EmptyMap.app", Some(&empty_map)),
        IconProbe::Damaged
    );
    assert_eq!(
        with_fork("BadIcns.app", Some(b"....icnsBAD.....icns")),
        IconProbe::Damaged
    );
    assert!(matches!(
        with_fork("Icns.app", Some(b"....icnsGOOD....icns")),
        IconProbe::Valid(_)
    ));
    assert!(matches!(
        with_fork("Legacy.app", Some(b"....ICN#........")),
        IconProbe::Valid(_)
    ));

    let plain = dir.path().join("Plain.app");
    std::fs::create_dir_all(&plain).unwrap();
    assert_eq!(probe_icon(&plain, decodes), IconProbe::None);

    let target = dir.path().join("outside");
    std::fs::write(&target, b"not-an-icon").unwrap();
    let linked = dir.path().join("Linked.app");
    std::fs::create_dir_all(&linked).unwrap();
    std::os::unix::fs::symlink(&target, custom_icon_path(&linked)).unwrap();
    assert!(has_custom_icon(&linked));
    assert!(!has_regular_custom_icon(&linked));
    assert_eq!(probe_icon(&linked, decodes), IconProbe::Foreign);
}

fn with_icon(bundle: &std::path::Path, fork: &[u8]) {
    std::fs::create_dir_all(bundle).unwrap();
    let icon = custom_icon_path(bundle);
    std::fs::write(&icon, []).unwrap();
    let mut path = icon.into_os_string();
    path.push("/..namedfork/rsrc");
    std::fs::write(path, fork).unwrap();
    set_custom_icon_flag(bundle).unwrap();
}

#[test]
fn a_copied_icon_replaces_the_one_an_earlier_quit_left_on_the_update() {
    let dir = tempfile::tempdir().unwrap();
    let (app, update) = (dir.path().join("Ardia.app"), dir.path().join("Update.app"));
    let mut large = b"....icnsNEW".to_vec();
    large.resize(3 << 20, 7);
    with_icon(&app, &large);
    let decodes = |_: &[u8]| true;
    std::fs::create_dir_all(&update).unwrap();
    copy_custom_icon(&app, &update).unwrap();
    assert!(has_custom_icon_flag(&update));
    assert_eq!(probe_icon(&update, decodes), probe_icon(&app, decodes));

    with_icon(&update, b"....icnsOLD");
    assert_ne!(probe_icon(&update, decodes), probe_icon(&app, decodes));
    copy_custom_icon(&app, &update).unwrap();
    assert!(has_custom_icon_flag(&update));
    assert_eq!(probe_icon(&update, decodes), probe_icon(&app, decodes));
}

#[test]
fn a_copy_the_system_refuses_leaves_no_trace_on_the_update() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let (app, update) = (dir.path().join("Ardia.app"), dir.path().join("Update.app"));
    with_icon(&app, b"....icnsGOOD");
    std::fs::create_dir_all(&update).unwrap();
    std::fs::set_permissions(&update, std::fs::Permissions::from_mode(0o555)).unwrap();
    let refused = copy_custom_icon(&app, &update);
    std::fs::set_permissions(&update, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert!(refused.is_err());
    assert!(!has_custom_icon(&update));
    assert!(!has_custom_icon_flag(&update));
    assert!(copy_custom_icon(&app, &dir.path().join("Gone.app")).is_err());

    for denied in ["writeextattr", "add_file"] {
        let chmod = |args: &[&str]| {
            let status = std::process::Command::new("/bin/chmod")
                .args(args)
                .arg(&update)
                .status();
            assert!(status.unwrap().success());
        };
        chmod(&["+a", &format!("everyone deny {denied}")]);
        assert!(copy_custom_icon(&app, &update).is_err(), "{denied}");
        assert!(!has_custom_icon(&update), "{denied}");
        assert!(!has_custom_icon_flag(&update), "{denied}");
        chmod(&["-N"]);
    }
    assert!(has_custom_icon_flag(&app));
}

fn codesign(args: &[&str], bundle: &std::path::Path) -> bool {
    std::process::Command::new("/usr/bin/codesign")
        .args(args)
        .arg(bundle)
        .output()
        .unwrap()
        .status
        .success()
}

#[test]
fn a_signed_update_stays_valid_with_the_copied_icon() {
    let dir = tempfile::tempdir().unwrap();
    let (app, update) = (dir.path().join("Ardia.app"), dir.path().join("Update.app"));
    with_icon(&app, b"....icnsGOOD");
    std::fs::create_dir_all(update.join("Contents/MacOS")).unwrap();
    std::fs::copy("/usr/bin/true", update.join("Contents/MacOS/Ardia")).unwrap();
    std::fs::write(
        update.join("Contents/Info.plist"),
        r#"<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
<key>CFBundleExecutable</key><string>Ardia</string>
<key>CFBundleIdentifier</key><string>dev.ardia.icon-test</string>
<key>CFBundlePackageType</key><string>APPL</string>
</dict></plist>"#,
    )
    .unwrap();
    let verify = ["--verify", "--deep", "--all-architectures"];
    assert!(codesign(&["--force", "--sign", "-"], &update));
    assert!(codesign(&verify, &update));

    copy_custom_icon(&app, &update).unwrap();
    assert!(has_custom_icon(&update) && has_custom_icon_flag(&update));
    assert!(codesign(&verify, &update), "the icon broke the signature");

    std::fs::write(update.join("Icon"), []).unwrap();
    assert!(!codesign(&verify, &update), "any other file breaks it");
}

#[test]
fn the_icon_flag_keeps_the_rest_of_the_finder_info() {
    use std::os::unix::ffi::OsStrExt;
    let dir = tempfile::tempdir().unwrap();
    let path = std::ffi::CString::new(dir.path().as_os_str().as_bytes()).unwrap();
    let name = std::ffi::CString::new(FINDER_INFO).unwrap();
    let mut info = [0u8; 32];
    info[9] = 0x0c;
    info[16] = 0x21;
    let set = unsafe {
        libc::setxattr(
            path.as_ptr(),
            name.as_ptr(),
            info.as_ptr().cast(),
            info.len(),
            0,
            0,
        )
    };
    assert_eq!(set, 0);
    set_custom_icon_flag(dir.path()).unwrap();
    info[HAS_CUSTOM_ICON_BYTE] = HAS_CUSTOM_ICON_BIT;
    let mut read = [0u8; 32];
    let len = unsafe {
        libc::getxattr(
            path.as_ptr(),
            name.as_ptr(),
            read.as_mut_ptr().cast(),
            read.len(),
            0,
            0,
        )
    };
    assert_eq!((len, read), (32, info));
}
