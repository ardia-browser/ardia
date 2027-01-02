use super::*;

#[test]
fn every_launch_keeps_a_sites_subdomains_in_separate_processes_unless_a_switch_turns_it_off() {
    let feature = "OriginKeyedProcessesByDefault".to_owned();
    for background in [false, true] {
        let mut options = LaunchOptions::new("/tmp/x");
        options.background = background;
        let args = options.to_args();
        assert!(enabled_features(&args).contains(&feature), "{args:?}");
        assert!(!disabled_features(&args).contains(&feature), "{args:?}");
        options.extra_switches = strings(&["--disable-features=OriginKeyedProcessesByDefault"]);
        let args = options.to_args();
        assert!(!enabled_features(&args).contains(&feature), "{args:?}");
        assert!(disabled_features(&args).contains(&feature), "{args:?}");
    }
}

#[test]
fn a_site_can_still_opt_out_of_a_process_for_each_origin() {
    let args = LaunchOptions::new("/tmp/x").to_args();
    assert!(!enabled_features(&args).contains(&"StrictOriginIsolation".to_owned()));
}
