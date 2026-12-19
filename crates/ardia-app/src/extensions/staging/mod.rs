use super::CrxInstallSlot;
use crate::coordinator::AppCoordinator;
use ardia_engine::EngineTabId;
use ardia_state::ProfileId;

#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;

#[cfg(unix)]
pub use unix::{StagedCrx, reclaim_dropped_crx_staging, stage_dropped_crx};
#[cfg(windows)]
pub use windows::{StagedCrx, reclaim_dropped_crx_staging, stage_dropped_crx};

pub const MAX_DROPPED_CRX: u64 = 1 << 30;
pub const DROPPED_CRX_FOLDER: &str = "DroppedExtensions";
#[cfg(any(unix, windows))]
const STAGED_CRX_NAME: &str = "extension.crx";
#[cfg(any(unix, windows))]
const STAGING_PREFIX: &str = "ardia-crx-";
#[cfg(any(unix, windows))]
const STAGING_MARKER: &str = ".ardia-staged-crx";

#[cfg(any(unix, windows))]
static STAGED_THIS_RUN: parking_lot::Mutex<std::collections::BTreeSet<String>> =
    parking_lot::Mutex::new(std::collections::BTreeSet::new());

#[cfg(any(unix, windows))]
fn refused(why: &str) -> std::io::Error {
    std::io::Error::new(std::io::ErrorKind::InvalidInput, why.to_owned())
}

#[cfg(any(unix, windows))]
fn is_staging_name(name: &[u8]) -> bool {
    name.strip_prefix(STAGING_PREFIX.as_bytes())
        .is_some_and(|id| id.len() == 32 && id.iter().all(u8::is_ascii_hexdigit))
}

impl AppCoordinator {
    pub(super) fn reserve_crx_install(&self) -> Option<CrxInstallSlot> {
        let active = self.bridge.lock().crx_installs.clone();
        let slot = CrxInstallSlot::reserve(active);
        if slot.is_none() {
            ardia_telemetry::counts::count("dropped_crx_refused");
            self.notify(
                ardia_state::windows::ToastKind::Error,
                "Too many extension installs. Finish one and try again.".to_owned(),
            );
        }
        slot
    }

    pub(super) fn probe_page_drop(&self, profile: ProfileId, tab: EngineTabId, paths: &[String]) {
        let Some(slot) = self.reserve_crx_install() else {
            return;
        };
        let paths = paths.to_vec();
        let me = self.weak();
        let token = crate::counted::token();
        let posted = token.clone();
        let started = crate::counted::thread_under("crx-probe", token, move || {
            if ardia_ui::host_data::crx_paths(&paths)
                && let Some(me) = me.upgrade()
            {
                me.post_under(posted, move |me| {
                    drop(slot);
                    if me
                        .page_drop_target(tab)
                        .is_none_or(|(owner, _)| owner != profile)
                    {
                        return;
                    }
                    for path in paths {
                        ardia_telemetry::counts::count("dropped_crx_from_pages");
                        me.stage_crx_install(&profile, Some(tab), &path);
                    }
                });
            }
        });
        if let Err(problem) = started {
            self.notify(
                ardia_state::windows::ToastKind::Error,
                format!("Couldn't add the extension: {problem}"),
            );
        }
    }
}
