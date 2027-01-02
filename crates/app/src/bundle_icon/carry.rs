use std::path::Path;

use super::{BundleIconWriter, Disk, IconProbe, disk_of_probe, remembered};

const DRAWN_FROM: char = '@';

pub fn carried(id: &str, artwork: &str) -> String {
    format!("{id}{DRAWN_FROM}{artwork}")
}

fn still_drawn(carried_id: &str, artwork: impl Fn(&str) -> Option<String>) -> Option<&str> {
    let (id, drawn_from) = carried_id.split_once(DRAWN_FROM)?;
    (artwork(id)? == drawn_from).then_some(id)
}

impl BundleIconWriter {
    pub(super) fn written(&self) -> Vec<(String, String)> {
        let mut written = self.disk.written();
        for (_, id) in &mut written {
            if let Some(same) = still_drawn(id, |id| self.disk.artwork(id)).map(str::to_owned) {
                *id = same;
            }
        }
        written
    }

    pub fn carry_latest_to(&self, update: &Path, shown: &str) -> Option<bool> {
        let synced = self.sync_now(self.ticket(None), shown);
        if synced.is_some_and(|synced| !synced.ok) {
            self.disk.clear_copied_icon(&self.disk.exclusive(), update);
            return None;
        }
        self.carry_to(update)
    }

    pub fn carry_to(&self, update: &Path) -> Option<bool> {
        let _turn = self.work.lock().unwrap_or_else(|p| p.into_inner());
        let exclusive = self.disk.exclusive();
        let probe = self.disk.probe();
        let written = self.written();
        let (IconProbe::Valid(icon), Disk::Ours(id)) = (&probe, disk_of_probe(&probe, &written))
        else {
            self.disk.clear_copied_icon(&exclusive, update);
            return None;
        };
        let id = self
            .disk
            .artwork(&id)
            .map_or_else(|| id.clone(), |artwork| carried(&id, &artwork));
        self.disk.remember(remembered(&written, icon, &id));
        Some(self.disk.copy_icon(&exclusive, update))
    }
}
