use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use ardia_state::history::HistoryEntry;
use ardia_state::{Action, ProfileId};
use gpui::{App, MouseButton, Pixels, Point, SharedString, Window, prelude::*};

use crate::host::UiHost;
use crate::library::model::LibraryMsg;
use crate::msg::{Emit, MenuTarget, Msg};
use crate::pages::history_model::host_label;
use crate::pages::links::{OpenMode, open_url};
use crate::primitives::pop_up_menu::{PopUpChoice, show_native};
use crate::window::chrome::Chrome;

pub type Opener = Rc<dyn Fn(Point<Pixels>, &mut Window, &mut App)>;

pub fn quieting(c: &Chrome, key: &crate::library::model::ItemKey, open: Opener) -> Opener {
    let window_key = c.window.id.as_str().to_owned();
    let key = key.clone();
    Rc::new(move |at, window, cx| {
        crate::library::details::quiet_for_menu(&window_key, &key, window, cx);
        open(at, window, cx);
    })
}

pub fn with_menu(row: gpui::Stateful<gpui::Div>, open: Opener) -> gpui::Stateful<gpui::Div> {
    let by_voice = Rc::clone(&open);
    row.on_mouse_down(MouseButton::Right, move |event, window, cx| {
        cx.stop_propagation();
        open(event.position, window, cx);
    })
    .on_a11y_action(
        gpui::accesskit::Action::ShowContextMenu,
        move |_, window, cx| {
            let at = window.mouse_position();
            by_voice(at, window, cx);
        },
    )
}

fn targeted(emit: &Emit, target: MenuTarget) -> Opener {
    let emit = emit.clone();
    Rc::new(move |at, window, cx| {
        emit.send(Msg::Menu(Some((target.clone(), at))), window, cx);
    })
}

pub fn download_menu(c: &Chrome, id: &str, path: &str) -> Opener {
    let shown = targeted(c.emit, MenuTarget::Download(id.to_owned()));
    let path = path.to_owned();
    Rc::new(move |at, window, cx| {
        crate::pages::downloads::recheck_file(&path);
        shown(at, window, cx);
    })
}

pub fn profile_menu(c: &Chrome, id: &ProfileId) -> Opener {
    targeted(c.emit, MenuTarget::ProfileItem(id.clone()))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VisitPick {
    Tab,
    Split,
    Window,
    Incognito,
    Copy,
    MoreFromSite,
    Remove,
}

pub fn visit_choices() -> Vec<(VisitPick, &'static str, &'static str, bool)> {
    vec![
        (
            VisitPick::Tab,
            "Open in New Tab",
            "plus.square.on.square",
            false,
        ),
        (
            VisitPick::Split,
            "Open in Split View",
            "rectangle.split.2x1",
            false,
        ),
        (VisitPick::Window, "New Window", "macwindow", false),
        (
            VisitPick::Incognito,
            "Incognito Window",
            "eyeglasses",
            false,
        ),
        (VisitPick::Copy, "Copy Link", "link", true),
        (
            VisitPick::MoreFromSite,
            "More from This Site",
            "magnifyingglass",
            false,
        ),
        (VisitPick::Remove, "Remove from History", "trash", true),
    ]
}

fn choices_of<T>(rows: &[(T, &'static str, &'static str, bool)]) -> Vec<PopUpChoice> {
    rows.iter()
        .map(|(_, title, symbol, separated)| {
            PopUpChoice::new(*title, false, Vec::new())
                .symbol(*symbol)
                .separated(*separated)
        })
        .collect()
}

pub fn visit_menu(c: &Chrome, entry: &HistoryEntry, owner: Option<ProfileId>) -> Opener {
    let host = Arc::clone(c.host);
    let emit = c.emit.clone();
    let window_id = c.window.id.clone();
    let active = c.active.map(|tab| tab.id.clone());
    let url = entry.url.clone();
    Rc::new(move |_, window, cx| {
        let rows = visit_choices();
        let choices = choices_of(&rows);
        let host_for_pick = Arc::clone(&host);
        let emit = emit.clone();
        let window_id = window_id.clone();
        let active = active.clone();
        let url = url.clone();
        let owner = owner.clone();
        show_native(
            None,
            &host,
            &choices,
            window,
            cx,
            move |index, window, cx| {
                let Some((pick, ..)) = rows.get(index) else {
                    return;
                };
                let open = |mode: OpenMode| match active.as_ref() {
                    Some(tab) => open_url(&host_for_pick, &window_id, tab, &url, mode),
                    None => {
                        let _ = host_for_pick.store().dispatch(Action::NewTab {
                            window: window_id.clone(),
                            tab: ardia_state::NewTab {
                                url: Some(url.clone()),
                                ..ardia_state::NewTab::default()
                            },
                        });
                    }
                };
                match pick {
                    VisitPick::Tab => open(OpenMode::Foreground),
                    VisitPick::Split => open(OpenMode::Split),
                    VisitPick::Window => open(OpenMode::Window),
                    VisitPick::Incognito => open(OpenMode::Incognito),
                    VisitPick::Copy => emit.send(Msg::Copy(url.clone()), window, cx),
                    VisitPick::MoreFromSite => emit.send(
                        Msg::Library(LibraryMsg::Query(SharedString::from(host_label(&url)))),
                        window,
                        cx,
                    ),
                    VisitPick::Remove => {
                        if let Some(profile) = owner.clone() {
                            emit.send(
                                Msg::Store(Action::RemoveHistoryPages {
                                    profile,
                                    urls: vec![url.clone()],
                                }),
                                window,
                                cx,
                            );
                        }
                    }
                }
            },
        );
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FilePick {
    Open,
    Reveal,
    CopyPath,
}

pub fn file_choices(reveal: &'static str) -> Vec<(FilePick, &'static str, &'static str, bool)> {
    vec![
        (FilePick::Open, "Open", "arrow.up.forward.app", false),
        (FilePick::Reveal, reveal, "folder", false),
        (FilePick::CopyPath, "Copy Path", "doc.on.doc", true),
    ]
}

pub fn file_menu(c: &Chrome, path: PathBuf, reveal: &'static str) -> Opener {
    let host: Arc<dyn UiHost> = Arc::clone(c.host);
    let emit = c.emit.clone();
    Rc::new(move |_, window, cx| {
        let rows = file_choices(reveal);
        let choices = choices_of(&rows);
        let host_for_pick = Arc::clone(&host);
        let emit = emit.clone();
        let path = path.clone();
        show_native(
            None,
            &host,
            &choices,
            window,
            cx,
            move |index, window, cx| {
                let shown = path.to_string_lossy().into_owned();
                match rows.get(index).map(|row| row.0) {
                    Some(FilePick::Open) => host_for_pick.open_folder_file(&path),
                    Some(FilePick::Reveal) => emit.send(Msg::Reveal(shown), window, cx),
                    Some(FilePick::CopyPath) => emit.send(Msg::Copy(shown), window, cx),
                    None => {}
                }
            },
        );
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_visit_menu_matches_the_history_page_row_menu() {
        let ours: Vec<&str> = visit_choices().iter().map(|row| row.1).collect();
        let page: Vec<String> = crate::pages::history_model::history_row_menu(1, false)
            .into_iter()
            .flatten()
            .map(|(_, title)| title)
            .collect();
        assert_eq!(ours, page);
        let separated: Vec<bool> = visit_choices().iter().map(|row| row.3).collect();
        assert_eq!(separated, [false, false, false, false, true, false, true]);
    }

    #[test]
    fn a_file_menu_opens_reveals_and_copies() {
        let titles: Vec<&str> = file_choices("Show in Finder")
            .iter()
            .map(|row| row.1)
            .collect();
        assert_eq!(titles, ["Open", "Show in Finder", "Copy Path"]);
    }
}
