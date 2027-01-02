use super::*;

#[test]
fn hdr_is_left_alone_by_default_and_clamped_to_sdr_when_disabled() {
    let installed = LaunchOptions::new("/Users/x/Library/Application Support/Ardia/Chromium");
    assert!(!installed.disable_hdr);
    assert!(
        !installed
            .to_args()
            .iter()
            .any(|arg| arg.starts_with("--force-color-profile="))
    );

    let mut off = installed;
    off.disable_hdr = true;
    let expected = format!("--force-color-profile={DISABLE_HDR_COLOR_PROFILE}");
    let args = off.to_args();
    assert!(args.contains(&expected), "{args:?}");
    assert_eq!(
        args.iter()
            .filter(|arg| arg.starts_with("--force-color-profile="))
            .count(),
        1,
        "{args:?}"
    );
}

#[test]
fn an_explicit_force_color_profile_switch_wins_over_disable_hdr() {
    let mut options = LaunchOptions::new("/tmp/x");
    options.disable_hdr = true;
    options.extra_switches = strings(&["--force-color-profile=srgb"]);
    let args = options.to_args();
    assert!(
        args.contains(&"--force-color-profile=srgb".to_owned()),
        "{args:?}"
    );
    assert_eq!(
        args.iter()
            .filter(|arg| arg.starts_with("--force-color-profile="))
            .count(),
        1,
        "{args:?}"
    );
}
