use gpui::SharedString;

use super::{MenuEntry, MenuItem};
use crate::msg::Msg;
use crate::primitives::icons::Icon;
use crate::window::chrome::Chrome;

pub fn tile_folder_menu(c: &Chrome, folder: &str) -> Vec<MenuEntry> {
    let active = c.window.active_tab();
    let mut entries: Vec<MenuEntry> = crate::sidebar::tab_strip::folder_members(c, folder)
        .iter()
        .map(|tab| {
            MenuItem::new(
                SharedString::from(format!("tile-folder-tab:{}", tab.id)),
                crate::window::chrome::tab_title(tab),
            )
            .verbatim()
            .checked(active == Some(&tab.id))
            .msg(Msg::Store(ardia_state::Action::ActivateTab {
                tab: tab.id.clone(),
            }))
            .entry()
        })
        .collect();
    entries.push(MenuEntry::Separator);
    entries.push(rename_folder_item(folder));
    entries
}

fn rename_folder_item(folder: &str) -> MenuEntry {
    MenuItem::new("tile-folder-rename", "Rename\u{2026}")
        .symbol("pencil")
        .msg(Msg::RenameTileFolder(folder.to_owned()))
        .entry()
}

fn tab_noun(count: usize) -> &'static str {
    if count == 1 { "Tab" } else { "Tabs" }
}

pub fn tile_folder_actions(c: &Chrome, folder: &str) -> Vec<MenuEntry> {
    let tabs = crate::sidebar::tab_strip::folder_members(c, folder);
    let loaded = crate::sidebar::folders::loaded_members(c.state, &tabs);
    let members: Vec<ardia_state::TabId> = tabs.iter().map(|t| t.id.clone()).collect();
    let count = members.len();
    let unpin = Msg::Stores(
        members
            .iter()
            .map(|tab| ardia_state::Action::SetPin {
                tab: tab.clone(),
                pin: None,
            })
            .collect(),
    );
    let unload = (!loaded.is_empty()).then(|| {
        MenuItem::new(
            "tile-folder-unload",
            format!("Unload {} {}", loaded.len(), tab_noun(loaded.len())),
        )
        .icon(Icon::Moon)
        .msg(Msg::CountBy(
            "top_apps_unloaded_from_menu",
            loaded.len() as u64,
        ))
        .msg(Msg::Store(crate::sidebar::folders::unload_members(
            c.state, &loaded,
        )))
        .entry()
    });
    let mut entries = vec![rename_folder_item(folder), MenuEntry::Separator];
    entries.extend(unload);
    entries.extend([
        MenuItem::new(
            "tile-folder-unpin",
            format!("Unpin {count} {}", tab_noun(count)),
        )
        .symbol("pin.slash")
        .msg(unpin)
        .entry(),
        MenuItem::new("tile-folder-remove", "Remove Folder")
            .symbol("folder.badge.minus")
            .msg(Msg::Stores(
                members
                    .iter()
                    .map(|tab| ardia_state::Action::SetPin {
                        tab: tab.clone(),
                        pin: Some(ardia_state::model::TabPin::TILE),
                    })
                    .collect(),
            ))
            .entry(),
    ]);
    entries
}
