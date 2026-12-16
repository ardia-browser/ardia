use super::*;

type ChipSpec = (EntryId, String, f32);

pub(super) fn titles(c: &Chrome) -> Vec<(EntryId, String)> {
    c.state
        .closed_groups_on_bar(c.window)
        .into_iter()
        .map(|group| {
            let name = group.group.name.trim();
            let title = if name.is_empty() {
                "Untitled group".to_owned()
            } else {
                name.to_owned()
            };
            (group.id.clone(), title)
        })
        .collect()
}

impl BarView {
    pub(super) fn dismiss_empty_overflow(&self, overflow: bool, cx: &mut App) {
        if !overflow && self.closed_groups_overflow.is_some() {
            self.ctx.ui.update(cx, |ui, cx| {
                ui.closed_groups_overflow = None;
                cx.notify();
            });
        }
    }

    pub(super) fn fit_lanes(
        &self,
        has_other: bool,
        window: &mut Window,
    ) -> (f32, Vec<ChipSpec>, bool) {
        let other_width = if has_other {
            1.0 + 12.0
                + fit::chip_width(
                    Some(text_width(crate::i18n::t("Other Bookmarks"), window)),
                    fit::ICON_BOX,
                )
        } else {
            0.0
        };
        let lane_room =
            (self.width - fit::PADDING * 2.0 - other_width).max(0.0) * fit::CLOSED_GROUPS_FRACTION;
        let closed_widths: Vec<_> = self
            .closed
            .iter()
            .map(|(_, title)| fit::chip_width(Some(text_width(title, window)), fit::ICON_BOX))
            .collect();
        let (shown_closed, closed_overflow) = fit::closed_group_fit(&closed_widths, lane_room);
        let mut lane: Vec<(EntryId, String, f32)> = Vec::new();
        for ((id, title), width) in self.closed.iter().zip(closed_widths).take(shown_closed) {
            lane.push((id.clone(), title.clone(), width));
        }
        let lane_used = lane
            .iter()
            .map(|(_, _, width)| width + fit::CLOSED_GAP)
            .sum::<f32>()
            + if closed_overflow {
                fit::OVERFLOW_WIDTH + fit::CLOSED_GAP
            } else {
                0.0
            };
        let room = (self.width - fit::PADDING * 2.0 - other_width - lane_used).max(0.0);
        (room, lane, closed_overflow)
    }

    pub(super) fn render_closed_groups(
        &self,
        lane: Vec<ChipSpec>,
        closed_overflow: bool,
        window: &Window,
    ) -> [Option<AnyElement>; 3] {
        let ctx = &self.ctx;
        let ink = self.ink;
        let p = ctx.p;
        let shown_closed_count = lane.len();
        let closed_lane = (!lane.is_empty()).then(|| {
            div()
                .flex()
                .items_center()
                .flex_none()
                .children(lane.into_iter().map(|(id, title, width)| {
                    let host = Arc::clone(&ctx.host);
                    let window_id = ctx.window.clone();
                    let tip = format!("Reopen {title}");
                    div().mr(px(fit::CLOSED_GAP)).child(chip(
                        ctx.host.as_ref(),
                        gpui::ElementId::Name(format!("bookmarks-bar-closed:{id}").into()),
                        None,
                        Some("folder"),
                        Some(title.into()),
                        Some(width),
                        ink,
                        false,
                        false,
                        &p,
                        Some(tip.into()),
                        true,
                        move |_, _, _| {
                            host.dispatch(Action::RestoreClosed {
                                id: id.clone(),
                                window: Some(window_id.clone()),
                            });
                        },
                    ))
                }))
        });
        let closed_overflow_button = closed_overflow.then(|| {
            let opener = self.ctx.clone();
            div()
                .relative()
                .child(measure(&ctx.ui, "closed-groups-overflow".into()))
                .child(chip(
                    ctx.host.as_ref(),
                    "bookmarks-bar-closed-groups-overflow",
                    None,
                    Some("chevron.right.2"),
                    None,
                    Some(fit::OVERFLOW_WIDTH),
                    ink,
                    false,
                    false,
                    &p,
                    Some("More closed groups".into()),
                    false,
                    move |_, _, cx| {
                        let Some(anchor) = opener.ui.read(cx).rect("closed-groups-overflow") else {
                            return;
                        };
                        opener.ui.update(cx, |ui, cx| {
                            ui.closed_groups_overflow = Some(anchor);
                            cx.notify();
                        });
                    },
                ))
        });
        let closed_groups_popup = self.closed_groups_overflow.filter(|_| closed_overflow).map(|anchor| {
            let hidden = self.closed.iter().skip(shown_closed_count);
            let items: Vec<_> = hidden
                .map(|(id, title)| NativeMenuItem::new(id.as_str(), title.clone(), "folder"))
                .collect();
            let chooser = self.ctx.clone();
            let closer = self.ctx.clone();
            crate::bookmarks_bar::popup::render(
                "closed-groups-overflow-menu",
                &items,
                gpui::point(px(anchor.x), px(anchor.y + anchor.h)),
                ctx.glass,
                &p,
                (false, false),
                Some((window.viewport_size().height - px(32.)).max(px(0.))),
                Rc::new(move |choice, _, cx| {
                    chooser.host.dispatch(Action::RestoreClosed {
                        id: EntryId::new(choice),
                        window: Some(chooser.window.clone()),
                    });
                    chooser.ui.update(cx, |ui, cx| {
                        ui.closed_groups_overflow = None;
                        cx.notify();
                    });
                }),
                Rc::new(move |cx| {
                    closer.ui.update(cx, |ui, cx| {
                        ui.closed_groups_overflow = None;
                        cx.notify();
                    });
                }),
                Rc::new(|_| {}),
            )
        });
        [
            closed_lane.map(IntoElement::into_any_element),
            closed_overflow_button.map(IntoElement::into_any_element),
            closed_groups_popup,
        ]
    }
}
