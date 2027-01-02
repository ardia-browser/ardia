use super::*;
use crate::chrome_slots::{SlotId, compose, shown_for, shown_in, shown_matching};

pub fn sidebar_body(c: &Chrome, window: &Window) -> AnyElement {
    compose(SlotId::SidebarRoot, c.window.id.as_str(), None, || {
        native_sidebar_body(c, window)
    })
}

pub(super) fn page_keys<'a>(c: &'a Chrome) -> (&'a str, state::ProfileId) {
    let (space, _) = super::drag::page_of(c.sections.profile.as_ref(), &c.window.profile_id);
    (c.window.id.as_str(), space)
}

pub(super) fn header(c: &Chrome) -> AnyElement {
    compose(SlotId::SidebarHeader, c.window.id.as_str(), None, || {
        super::header::header(c)
    })
}

const PAGE_LIVE_SLOTS: [SlotId; 5] = [
    SlotId::SidebarTabRow,
    SlotId::SidebarGroupRow,
    SlotId::SidebarTabs,
    SlotId::SidebarPinned,
    SlotId::ComponentButton,
];

fn page_slots_require_live_render(window: &str) -> bool {
    tile_transition::in_motion(window)
        || pinned_grid::glide::in_motion(window)
        || PAGE_LIVE_SLOTS
            .into_iter()
            .any(crate::chrome_slots::inspection::inspecting)
        || shown_in(SlotId::ComponentButton, window)
}

fn entry_shows_tab(
    state: &state::BrowserState,
    window: &str,
    entry: &model::Entry,
    key: &str,
) -> bool {
    match entry {
        model::Entry::Tab { tab, .. } => tab.id.as_str() == key,
        model::Entry::Split { .. } => false,
        model::Entry::Group {
            group, children, ..
        } => {
            if !group.collapsed {
                return children
                    .iter()
                    .any(|child| entry_shows_tab(state, window, child, key));
            }
            let rows = model::FoldedRows::new(state, window, group);
            children
                .iter()
                .any(|child| folded_entry_shows_tab(&rows, child, key))
        }
    }
}

fn folded_entry_shows_tab(rows: &model::FoldedRows, entry: &model::Entry, key: &str) -> bool {
    match entry {
        model::Entry::Tab { tab, .. } => tab.id.as_str() == key && rows.keeps(entry),
        model::Entry::Split { .. } => false,
        model::Entry::Group { children, .. } => children
            .iter()
            .any(|child| folded_entry_shows_tab(rows, child, key)),
    }
}

fn entry_shows_group(
    state: &state::BrowserState,
    window: &str,
    entry: &model::Entry,
    key: &str,
) -> bool {
    let model::Entry::Group {
        group, children, ..
    } = entry
    else {
        return false;
    };
    if group.id.as_str() == key {
        return true;
    }
    if !group.collapsed {
        return children
            .iter()
            .any(|child| entry_shows_group(state, window, child, key));
    }
    let rows = model::FoldedRows::new(state, window, group);
    children
        .iter()
        .filter(|child| rows.keeps(child))
        .any(|child| entry_shows_group(state, window, child, key))
}

fn pinned_entry_matches(
    pinned: &[model::Entry],
    retained: live_folders::FoldedPinned<'_>,
    mut predicate: impl FnMut(&model::Entry) -> bool,
) -> bool {
    match retained {
        live_folders::FoldedPinned::Expanded => pinned.iter().any(predicate),
        live_folders::FoldedPinned::Entry { index, tab } => pinned
            .get(index)
            .is_some_and(|entry| model::with_folded_pin_kept(Some(tab), || predicate(entry))),
        live_folders::FoldedPinned::Empty | live_folders::FoldedPinned::LiveFolder { .. } => false,
    }
}

pub(super) fn page_requires_live_render(c: &Chrome, profile: &ProfileId) -> bool {
    let window = c.window.id.as_str();
    if page_slots_require_live_render(window)
        || shown_for(SlotId::SidebarTabs, window, Some(profile.as_str()))
        || shown_for(SlotId::SidebarPinned, window, Some(profile.as_str()))
    {
        return true;
    }
    let sections = c.sections;
    let retained = std::cell::OnceCell::new();
    let retained =
        || *retained.get_or_init(|| live_folders::folded_pinned(c, profile, &sections.pinned));
    shown_matching(SlotId::SidebarTabRow, window, |key| {
        pinned_entry_matches(&sections.pinned, retained(), |entry| {
            entry_shows_tab(c.state, window, entry, key)
        }) || sections
            .unpinned
            .iter()
            .any(|entry| entry_shows_tab(c.state, window, entry, key))
    }) || shown_matching(SlotId::SidebarGroupRow, window, |key| {
        pinned_entry_matches(&sections.pinned, retained(), |entry| {
            entry_shows_group(c.state, window, entry, key)
        }) || sections
            .unpinned
            .iter()
            .any(|entry| entry_shows_group(c.state, window, entry, key))
    })
}

pub(super) fn tiles_shown(c: &Chrome, profile: &ProfileId, empty: bool) -> bool {
    if empty {
        tile_transition::grid_emptied(c, profile.as_str());
    }
    !empty || has_pinned(c, profile)
}

pub(super) fn has_pinned(c: &Chrome, profile: &ProfileId) -> bool {
    shown_for(
        SlotId::SidebarPinned,
        c.window.id.as_str(),
        Some(profile.as_str()),
    )
}

pub(super) fn tile_grid(
    c: &Chrome,
    profile: &ProfileId,
    inner: f32,
    place: drag::GridPlace,
) -> AnyElement {
    compose(
        SlotId::SidebarPinned,
        c.window.id.as_str(),
        Some(profile.as_str()),
        || {
            if c.sections.tiles.is_empty() {
                tile_transition::grid_emptied(c, profile.as_str());
                div().into_any_element()
            } else {
                pinned_grid::pinned_grid(c, profile, &c.sections.tiles, inner, place)
            }
        },
    )
}

pub(super) fn rows(
    c: &Chrome,
    sections: &model::Sections,
    profile: &ProfileId,
    inline_new_tab: bool,
    tiles_above: Option<bool>,
    list: (&str, &gpui::ScrollHandle),
    viewport_hint: f32,
) -> AnyElement {
    compose(
        SlotId::SidebarTabs,
        c.window.id.as_str(),
        Some(profile.as_str()),
        || {
            native_rows(
                c,
                sections,
                profile,
                inline_new_tab,
                tiles_above,
                list,
                viewport_hint,
            )
        },
    )
}

pub(super) fn layout(
    c: &Chrome,
    gpui_window: &Window,
    position: f32,
    index: Option<usize>,
    page_height: f32,
    show_field: bool,
) -> AnyElement {
    use crate::chrome_slots::{Portal, native_slot};
    let window = c.window.id.as_str();
    let bottom = footer(c, position);
    let region = || {
        gpui::StyleRefinement::default()
            .relative()
            .flex()
            .flex_col()
    };
    let fixed = |name: &'static str| native_slot(Some(name.into())).styled(region().flex_none());
    let stock = || {
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(fixed("sidebar.header"))
            .when(show_field, |this| this.child(fixed("sidebar.field")))
            .child(native_slot(Some("sidebar.pages".into())).styled(region().flex_1().min_h_0()))
            .when(bottom.is_some(), |this| this.child(fixed("sidebar.footer")))
            .into_any_element()
    };
    let mut portal = Portal::new(compose(SlotId::SidebarLayout, window, None, stock))
        .named("sidebar.header", header(c))
        .named(
            "sidebar.pages",
            pages(c, gpui_window, position, index, page_height),
        );
    if show_field {
        let row =
            crate::content::toolbar::extension_row::extension_row(c, super::sidebar_inner_width(c));
        portal = portal.named(
            "sidebar.field",
            div()
                .child(address_field(c))
                .children(row)
                .into_any_element(),
        );
    }
    if let Some(bottom) = bottom {
        portal = portal.named("sidebar.footer", bottom);
    }
    portal.into_any_element()
}

fn native_sidebar_body(c: &Chrome, window: &Window) -> AnyElement {
    let now = crate::sidebar::motion_clock::now();
    let show_field = c.layout.sidebar_field;
    let extension_row =
        crate::content::toolbar::extension_row::height(c, super::sidebar_inner_width(c));
    let mut layout = *c.layout;
    layout.first_row_top += extension_row;
    let c = &Chrome {
        drag_source: Default::default(),
        memo: Default::default(),
        layout: &layout,
        ..*c
    };
    let index = paging_index(c);
    let window_key = c.window.id.as_str().to_owned();
    let (position, pager_moving) = super::library::sync(c, index, now);
    let field = if show_field {
        SIDEBAR_FIELD_ROW + SIDEBAR_FIELD_GAP
    } else {
        0.0
    };
    let page_height =
        (c.layout.height - c.layout.header - field - extension_row - footer_height(c)).max(0.0);
    let composited = pager_moving
        && super::pager::layers::play_whole_settle(&window_key, &c.state.profile_order, window);
    let frames = Frames::for_motion(
        (pager_moving && !composited) || tile_transition::in_motion(&window_key),
        footer_moving(&window_key, now),
    );
    let swipe: SwipeHandler = std::rc::Rc::new(swipe_handler(c, c.layout.sidebar_width, index));
    let surface = c;
    let ink = c.ink();
    let c = &ink;
    div()
        .id("sidebar-body")
        .size_full()
        .flex()
        .flex_col()
        .px(px(sidebar::INSET))
        .text_color(c.p.text)
        .on_scroll({
            let swipe = swipe.clone();
            move |event, window, cx| swipe(event, window, cx)
        })
        .can_drop({
            let key = window_key.clone();
            move |_, _, _| drag::live_drag(&key).is_some()
        })
        .on_drop({
            let drops = drag::DropContext::new(c);
            move |dropped: &crate::window::chrome::TabDrag, window, cx| {
                drops.drop(dropped, window, cx)
            }
        })
        .children(mouse_buttons::profile_step_area(c))
        .child(list_motion::pass_probe(&window_key))
        .child(stray_gestures(window_key, swipe))
        .map(|this| {
            if shown_in(SlotId::SidebarLayout, c.window.id.as_str())
                || crate::chrome_slots::inspection::inspecting(SlotId::SidebarLayout)
            {
                this.child(slots::layout(
                    c,
                    window,
                    position,
                    index,
                    page_height,
                    show_field,
                ))
            } else {
                this.child(header(c))
                    .when(show_field, |this| this.child(address_field(c)))
                    .children(crate::content::toolbar::extension_row::extension_row(
                        c,
                        super::sidebar_inner_width(c),
                    ))
                    .child(pages(c, window, position, index, page_height))
                    .children(footer(c, position))
            }
        })
        .child(frames)
        .children(composited.then(|| super::pager::layers::until_landed(c)))
        .child(folders::folder_panel(
            surface,
            &surface.sections.tiles,
            surface.layout.first_row_top,
        ))
        .children(drag::pin_slot_overlay(surface))
        .into_any_element()
}

pub(super) fn can_anchor_pins(c: &Chrome, first: &ProfileId, second: &ProfileId) -> bool {
    pinned_shown()
        && state::pin_share::top_apps_shared(c.state, first, second)
        && !has_pinned(c, first)
        && !has_pinned(c, second)
}

#[gpui::test]
fn picking_requires_live_sidebar_rows_without_plugins(cx: &mut gpui::TestAppContext) {
    use crate::chrome_slots::inspection;
    cx.update(|cx| {
        assert!(!page_slots_require_live_render("window"));
        inspection::change(
            inspection::Inspection {
                picking: true,
                ..Default::default()
            },
            cx,
        );
        assert!(page_slots_require_live_render("window"));
        inspection::reset(cx);
        assert!(!page_slots_require_live_render("window"));
    });
}
