use super::*;

pub(super) fn pages(
    c: &Chrome,
    frame: &StripFrame,
    index: usize,
    position: f32,
    clip_shown: f32,
    current: gpui::Stateful<gpui::Div>,
) -> AnyElement {
    let flare = if frame.floating { 0.0 } else { FLARE };
    let page_width = (frame.width - frame.left - frame.right).max(0.0);
    let width = page_width + flare * 2.0;
    let offset = |slot: usize| (slot as f32 - position) * width;
    let order = &c.state.profile_order;
    let neighbours = crate::sidebar::visible_slots(position, order.len())
        .into_iter()
        .filter(|slot| *slot != index)
        .map(|slot| {
            let profile = &order[slot];
            let sections = crate::sidebar::model::shared_sections_for(
                c.state,
                c.window.id.as_str(),
                Some(profile),
            );
            let look = c.look.of_profile(c.state, profile);
            let ink = look.ink();
            let other = Chrome {
                drag_source: Default::default(),
                sections: &sections,
                active: crate::sidebar::page_active(c, profile),
                look: ink,
                p: &ink.p,
                ..*c
            };
            div()
                .id(("strip-profile", slot))
                .absolute()
                .left(px(offset(slot)))
                .top_0()
                .size_full()
                .overflow_hidden()
                .child(preview(&other, page_width, flare))
        });
    div()
        .absolute()
        .left(px(frame.left - flare))
        .top_0()
        .w(px(width))
        .h(px(STRIP_HEIGHT))
        .overflow_hidden()
        .child(current.left(px(clip_shown + offset(index))))
        .children(neighbours)
        .child(div().absolute().inset_0().block_mouse_except_scroll())
        .into_any_element()
}

fn preview(c: &Chrome, page_width: f32, flare: f32) -> AnyElement {
    let rows = c.sections.strip.get_or_init(|| Arc::new(StripRows::new(c)));
    let window = c.window.id.as_str();
    let even = crate::sidebar::strip_modes::list_mode(c.state, window)
        != ardia_state::settings::TabStripMode::Classic;
    let titled: HashSet<_> = if even {
        HashSet::new()
    } else {
        title_needs_for(c.state, window, c.sections.profile.as_ref())
            .into_iter()
            .collect()
    };
    let needs = |tab: &TabId| even || titled.contains(tab);
    let active = c
        .active
        .map(|t| t.id.clone())
        .unwrap_or_else(|| TabId::new(""));
    let measures = Measures {
        group_chip: &|id| strip_group_width(c.state, id),
        folder_chip: &|id| folder_chip_width(c, id),
        needs_title: &needs,
        new_tab_room: new_tab_room(c.state.settings.show_tab_menu_button),
    };
    let fit = if even {
        crate::sidebar::strip_modes::EVEN_FIT
    } else {
        strip_fit(&rows.entries, &active, page_width, &measures)
    };
    let layout = layout_strip(&rows.entries, &active, page_width, &measures, fit, None);
    let ctx = StripCtx {
        active,
        widths: layout.widths,
        needs: &needs,
    };
    let mut slots = layout.slots.iter();
    let mut start = 0.0;
    let items = rows.entries.iter().filter_map(|entry| {
        if let Entry::Dock(ids) = entry {
            start = dock_span(ids.len());
            return Some(pinned_dock(c, ids));
        }
        let slot = slots.next()?;
        if start + slot.left > page_width + flare {
            return None;
        }
        match entry {
            Entry::Member(m) => member(c, m, &ctx),
            Entry::Group {
                id,
                collapsed,
                members,
            } => Some(strip_group(
                c,
                GroupView {
                    id,
                    collapsed: *collapsed,
                    members,
                    chip: (measures.group_chip)(id),
                    drawn: Some(slot.width),
                    glide: None,
                },
                &ctx,
                &measures,
            )),
            Entry::Dock(_) => None,
        }
    });
    div()
        .size_full()
        .flex()
        .items_start()
        .gap(px(GAP))
        .pl(px(flare))
        .children(items)
        .when(
            layout.tabs_end + GAP + measures.new_tab_room <= page_width,
            |this| this.child(new_tab_buttons(c, None)),
        )
        .into_any_element()
}
