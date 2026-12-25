use ardia_state::GroupId;
use gpui::SharedString;

use crate::msg::Msg;
use crate::popovers::context_menu::{MenuEntry, MenuItem};
use crate::primitives::icons::Icon;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum SharedFolderMenu {
    #[default]
    Unavailable,
    Share,
    Shared {
        status: String,
    },
}

pub const SHARED_FOLDER_COMMAND: &str = "sharedFolder:";
pub const ADD_SHARED_FOLDER: &str = "addSharedFolder";

fn shared_command(kind: &str, group: &GroupId) -> Msg {
    Msg::Command(SharedString::from(format!(
        "{SHARED_FOLDER_COMMAND}{kind}:{group}"
    )))
}

pub fn shared_folder_items(group: &GroupId, shared: &SharedFolderMenu) -> Vec<MenuEntry> {
    let share = MenuItem::new("shareFolder", "Share Folder…")
        .icon(Icon::PersonBadgePlus)
        .msg(shared_command("share", group))
        .entry();
    match shared {
        SharedFolderMenu::Unavailable => Vec::new(),
        SharedFolderMenu::Share => vec![share],
        SharedFolderMenu::Shared { status } => vec![MenuEntry::submenu(
            "sharedFolder",
            "Shared Folder",
            Some(Icon::PersonTwo),
            vec![
                MenuItem::new("sharedStatus", status.clone())
                    .enabled(false)
                    .entry(),
                MenuEntry::Separator,
                share,
                MenuItem::new("copyShareCode", "Copy Share Code")
                    .icon(Icon::Key)
                    .msg(shared_command("copyCode", group))
                    .entry(),
                MenuItem::new("useShareCode", "Use Copied Share Code")
                    .icon(Icon::Key)
                    .msg(shared_command("useCode", group))
                    .entry(),
                MenuItem::new("revealFolder", crate::platform_copy::SHOW_IN_FILE_MANAGER)
                    .icon(Icon::Folder)
                    .msg(shared_command("reveal", group))
                    .entry(),
                MenuItem::new("stopSyncing", "Stop Syncing Folder")
                    .icon(Icon::IcloudSlash)
                    .msg(shared_command("stop", group))
                    .entry(),
            ],
        )],
    }
}
