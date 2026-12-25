use super::*;

pub(super) fn run_bar_choice(
    ctx: &BarCtx,
    node: Option<BookmarkId>,
    choice: &str,
    window: &mut Window,
    cx: &mut App,
) {
    let Some(tree) = ctx.tree() else {
        return;
    };
    let found = node.as_ref().and_then(|id| tree.get(id.as_str()).cloned());
    match &found {
        Some(BookmarkNode::Url { url, title, .. }) => {
            if run_link_choice(
                &ctx.host,
                &ctx.window,
                choice,
                &[(url.clone(), title.clone())],
                LINKS_MANY,
                cx,
            ) {
                return;
            }
        }
        Some(BookmarkNode::Folder { id, .. }) => {
            let links = edits::folder_links(&tree, id.as_str());
            if run_link_choice(&ctx.host, &ctx.window, choice, &links, FOLDER_MANY, cx) {
                return;
            }
            match choice {
                "addGroup" => add_folder_to_sidebar(&ctx.host, id, &ctx.window, &ctx.profile),
                "restoreArc" => restore_arc(&ctx.host, id, &ctx.window, &ctx.profile),
                _ => {}
            }
        }
        None => {}
    }
    let node_id = found.as_ref().map(|n| n.id().clone());
    let parent = found
        .as_ref()
        .and_then(BookmarkNode::parent)
        .cloned()
        .unwrap_or_else(|| tree.bar());
    let index = node_id
        .as_ref()
        .and_then(|id| tree.children(parent.as_str()).iter().position(|c| c == id))
        .map(|at| at + 1);
    if bookmark_clipboard::run_choice(
        ctx,
        choice,
        found.as_ref(),
        node_id.as_ref(),
        &parent,
        index,
    ) {
        return;
    }
    match choice {
        "edit" | "rename" => {
            if let Some(id) = node_id {
                dialog::open_editor(ctx, Some(id), false, None, None, window, cx);
            }
        }
        "delete" => {
            if let Some(id) = node_id {
                edits::remove_many(ctx.host.store(), &ctx.profile, std::slice::from_ref(&id));
            }
        }
        "addPage" => dialog::open_editor(ctx, None, false, Some(parent), index, window, cx),
        "hide" => ctx.host.dispatch(Action::UpdateSettings {
            patch: SettingsPatch::new().set("bookmarksImportDismissed", true),
            from_sync: false,
        }),
        "addFolder" => dialog::prompt_new_folder(ctx, parent, index, None, cx),
        "manage" => ctx.host.dispatch(Action::SetPopover {
            window: ctx.window.clone(),
            popover: Some(Popover::Custom("command:manageBookmarks".into())),
        }),
        "toggleBar" => {
            let state = ctx.host.store().snapshot();
            let shown = state
                .window(ctx.window.as_str())
                .is_some_and(|w| shown_in(&state, w));
            ctx.host.dispatch(Action::UpdateSettings {
                patch: SettingsPatch::new()
                    .set("bookmarksBar", if shown { "never" } else { "always" }),
                from_sync: false,
            });
        }
        _ => {}
    }
}
