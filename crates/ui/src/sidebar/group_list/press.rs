use gpui::{App, ClickEvent, Window};
use state::groups::TabGroup;
use state::{Action, GroupPatch};

use crate::click_chain;
use crate::msg::{Msg, RenameTarget};
use crate::window::chrome::Chrome;

pub(super) fn toggle_or_rename(
    c: &Chrome,
    group: &TabGroup,
    shows_extra: bool,
) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    let patch = if !group.collapsed || !shows_extra {
        GroupPatch {
            collapsed: Some(!group.collapsed),
            ..GroupPatch::default()
        }
    } else {
        GroupPatch {
            shown_tab_ids: Some(Vec::new()),
            ..GroupPatch::default()
        }
    };
    let toggle = Msg::Store(Action::UpdateGroup {
        group: group.id.clone(),
        patch,
    });
    let rename = Msg::Rename(Some(RenameTarget::Group(group.id.clone())));
    let target = format!("group-clicks:{}", group.id.as_str());
    let emit = c.emit.clone();
    move |event, window, cx| {
        let clicks = click_chain::click(&target, event, window);
        emit.send(toggle.clone(), window, cx);
        if clicks == 2 {
            emit.send(rename.clone(), window, cx);
        }
    }
}
