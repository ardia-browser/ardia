use super::{
    Backup, DAILY_BACKUP, LoadOptions, MIGRATION_BACKUP, SessionData, SessionSource, backups, load,
};
use crate::BrowserState;
use crate::model::Millis;
use crate::persistence::DataDir;

pub(super) const LISTS_OF_CLOSED_PAGES: [&str; 5] = [
    "closedTabs",
    "closedWindows",
    "closedGroups",
    "deletedGroups",
    "cleanedTabs",
];

#[derive(Default)]
pub(super) enum ControlChoice {
    #[default]
    Unknown,
    Allowed,
    Denied {
        at: Option<f64>,
        revision: u64,
    },
}

impl ControlChoice {
    pub(super) fn keep_denial(&mut self, data: &mut SessionData) {
        const KEY: &str = "cliControl";
        let meta = &mut data.settings_meta;
        match self {
            Self::Unknown if meta.chosen_here(KEY) => {
                *self = if data.settings.cli_control {
                    Self::Allowed
                } else {
                    Self::Denied {
                        at: meta.chosen_at.get(KEY).copied(),
                        revision: meta.choice_revision(KEY),
                    }
                };
            }
            Self::Denied { at, revision } => {
                data.settings.cli_control = false;
                meta.restore_explicit_choice(KEY, *at, *revision);
            }
            _ => {}
        }
    }
}

pub(crate) fn opened_copy_is_from(
    dir: &DataDir,
    options: LoadOptions,
    now: Millis,
) -> Option<Millis> {
    let loaded = load(dir, options, now, |data| BrowserState::hydrate(data, now));
    let SessionSource::Backup { name, .. } = loaded.report.source else {
        return None;
    };
    let copies = backups(dir, &[DAILY_BACKUP, MIGRATION_BACKUP], now);
    let opened = copies.iter().find(|copy| copy.name == name)?;
    if opened.at <= now {
        return Some(opened.at);
    }
    let series = |copy: &Backup| copy.name.starts_with(DAILY_BACKUP);
    let written_before =
        |copy: &&Backup| series(copy) == series(opened) && copy.seq < opened.seq && copy.at <= now;
    let earlier = copies.iter().filter(written_before);
    earlier.map(|copy| copy.at).max()
}
