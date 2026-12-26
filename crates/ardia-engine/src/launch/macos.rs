use crate::launch::{NETWORK_LAUNCH_FAILURE_OUTLIVES_SESSION, PWA_NAVIGATION_CAPTURING};

pub(crate) fn append_features(args: &mut Vec<String>) {
    args.push("--enable-features=AlignWakeUps,TimerSlackMac,Canvas2dDeferredFlush".into());
    args.push(format!(
        "--disable-features={PWA_NAVIGATION_CAPTURING},{NETWORK_LAUNCH_FAILURE_OUTLIVES_SESSION}"
    ));
}
