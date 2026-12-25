use super::BarCtx;
use ardia_state::bookmarks::{BookmarkClipboardCommand, BookmarkNode};
use ardia_state::{Action, BookmarkId};

pub(super) fn run_choice(
    ctx: &BarCtx,
    choice: &str,
    found: Option<&BookmarkNode>,
    node_id: Option<&BookmarkId>,
    parent: &BookmarkId,
    index: Option<usize>,
) -> bool {
    match choice {
        "bookmarkCopy" => {
            if let Some(id) = node_id {
                ctx.host
                    .dispatch(Action::BookmarkClipboard(BookmarkClipboardCommand::Copy {
                        profile: ctx.profile.clone(),
                        ids: vec![id.clone()],
                    }));
            }
        }
        "bookmarkCut" => {
            if let Some(id) = node_id {
                ctx.host
                    .dispatch(Action::BookmarkClipboard(BookmarkClipboardCommand::Cut {
                        profile: ctx.profile.clone(),
                        ids: vec![id.clone()],
                    }));
            }
        }
        "bookmarkPaste" => {
            let (parent, index) = match found {
                Some(BookmarkNode::Folder { id, .. }) => (id.clone(), None),
                _ => (parent.clone(), index),
            };
            ctx.host
                .dispatch(Action::BookmarkClipboard(BookmarkClipboardCommand::Paste {
                    profile: ctx.profile.clone(),
                    parent: Some(parent),
                    index,
                }));
        }
        _ => return false,
    }
    true
}
