use super::*;

pub fn preview(
    c: &Chrome,
    stepped: &Stepped,
    downloads: &[Download],
    button: f32,
) -> Option<AnyElement> {
    if stepped.appear <= 0.0 && !stepped.shown {
        return None;
    }
    let rows: Vec<&Download> = downloads.iter().take(COUNT).collect();
    if rows.is_empty() {
        return None;
    }
    let slot = crate::sidebar::footer::footer_slot();
    let place = placement(
        c.layout.sidebar_width,
        slot.left,
        slot.size,
        button,
        rows.len(),
    );
    let motion = motion_at(stepped.appear, place, stepped.hover.still());
    let window_key = c.window.id.as_str().to_owned();
    let names: Vec<&str> = rows.iter().map(|d| d.filename.as_str()).collect();
    let room = text_room(place.width, false);
    let faces: Vec<AnyElement> = rows
        .iter()
        .map(|download| face(c, download, &names, place.width, room))
        .collect();
    let sidebar_rect = c.layout.sidebar.unwrap_or(crate::window::layout::Rect {
        x: 0.0,
        y: 0.0,
        w: c.layout.sidebar_width,
        h: c.layout.height,
    });
    let rect = crate::window::layout::Rect {
        x: sidebar_rect.x + INSET,
        y: sidebar_rect.y + sidebar_rect.h
            - (ardia_theme::layout::sidebar::FOOTER_HEIGHT - slot.bottom - slot.size)
            - slot.size
            - LIFT
            - place.height,
        w: place.width,
        h: place.height,
    };
    let backdrop = crate::sidebar::peek_backdrop::peek_backdrop(
        &c.look.treatment,
        true,
        [c.layout.width, c.layout.height],
        rect,
    );
    let corner = card_radius();
    let interactive = stepped.shown;
    let card = div()
        .id("library-hover-preview")
        .debug_selector(|| "library-hover-preview".into())
        .a11y(crate::primitives::a11y::Role::Group, "Recent Downloads")
        .absolute()
        .left(px(place.left + motion.dx))
        .bottom(px(place.bottom - motion.dy))
        .w(px(place.width))
        .h(px(place.height))
        .rounded(px(corner))
        .scale(motion.scale)
        .opacity(motion.opacity)
        .opacity_group()
        .when(interactive, |this| {
            this.occlude().on_hover({
                let window_key = window_key.clone();
                move |inside, window, cx| {
                    let now = crate::sidebar::motion_clock::now();
                    with_hover(&window_key, |hover| {
                        if *inside {
                            hover.enter_preview();
                        } else {
                            hover.leave_preview(now);
                        }
                    });
                    redraw_after(window, cx);
                }
            })
        })
        .child(
            gpui::visual_effect(backdrop.material)
                .absolute()
                .inset_0()
                .rounded(px(corner))
                .emphasized(true)
                .appearance(backdrop.appearance)
                .layers(backdrop.layers),
        )
        .child(
            div()
                .relative()
                .pt(px(PAD))
                .px(px(row_inset()))
                .flex()
                .flex_col()
                .children(faces),
        );
    Some(gpui::deferred(card).with_priority(1).into_any_element())
}

fn thumb(c: &Chrome, download: &Download, exists: bool, done: bool) -> AnyElement {
    let media = crate::library::items::media_type_of(download);
    let picture = (done
        && exists
        && matches!(
            media,
            Some(crate::library::MediaKind::Image | crate::library::MediaKind::Video)
        ))
    .then(|| {
        crate::library::thumbs::thumbnail_asked(
            c,
            std::path::Path::new(&download.path),
            THUMB,
            download.is_private(),
        )
    })
    .flatten();
    div()
        .flex_none()
        .size(px(THUMB))
        .flex()
        .items_center()
        .justify_center()
        .opacity(if exists {
            1.0
        } else {
            crate::library::panel::MISSING_OPACITY
        })
        .child(match picture {
            Some(picture) => gpui::img(picture)
                .size(px(THUMB))
                .rounded(px(THUMB_RADIUS))
                .object_fit(gpui::ObjectFit::Cover)
                .into_any_element(),
            None => crate::library::downloads::file_icon(c, download, THUMB, true),
        })
        .into_any_element()
}

fn face(c: &Chrome, download: &Download, names: &[&str], width: f32, room: f32) -> AnyElement {
    let p = *c.p;
    let id = download.id.as_str().to_owned();
    let exists = file_exists(download);
    let done = download.state == DownloadState::Finished;
    let blocked = awaits_keep(download);
    let running = download.state == DownloadState::Downloading && !blocked;
    let filename = if download.filename.is_empty() {
        "Download"
    } else {
        download.filename.as_str()
    };
    let now = chrono::Utc::now().timestamp_millis();
    let (tone, choices) = preview_line_choices(download, exists, now);
    let room = if blocked {
        text_room(width, true)
    } else {
        room
    };
    let mut name = fitted_name(filename, names, room);
    if name.kept.is_empty() {
        let body = type_size::body() * CHAR_WIDTH;
        let fits = if body > 0.0 {
            ((room - FIT_SLACK) / body).floor().max(8.0) as usize
        } else {
            8
        };
        name.head = crate::library::format::middle_truncated(filename, fits);
    }
    let small = type_size::caption();
    let meta =
        first_that_fits(&choices, room - FIT_SLACK, |text| text_width(text, small)).to_owned();
    let label = SharedString::from(format!(
        "{filename}, {}",
        choices.first().map_or("", String::as_str)
    ));
    let name_color = if exists {
        p.text.opacity(LABEL_ALPHA)
    } else {
        p.text_secondary
    };
    let meta_color = match tone {
        Tone::Secondary => p.text_secondary,
        Tone::Destructive => p.destructive,
    };
    let progress = if download.total > 0.0 {
        (download.received / download.total) as f32
    } else {
        0.0
    };
    let emit = c.emit.clone();
    let window_key = c.window.id.as_str().to_owned();
    let path = download.path.clone();
    let draggable = done && exists && !download.path.is_empty();
    let row = div()
        .id(SharedString::from(format!("library-hover-row:{id}")))
        .debug_selector({
            let id = id.clone();
            move || format!("library-hover-row:{id}")
        })
        .a11y_button(label)
        .h(px(ROW))
        .w_full()
        .flex()
        .items_center()
        .gap(px(GAP))
        .px(px(row_pad()))
        .rounded(px(row_radius()))
        .map(|this| TabControl::hover_wash(this, p.menu_hover))
        .map(|this| TabControl::press_wash(this, p.popover_row_pressed))
        .on_click(move |_, window, cx| {
            vanish_now(&window_key);
            let msg = if done {
                Msg::OpenDownload(path.clone())
            } else {
                Msg::Library(LibraryMsg::OpenTo(EntryCause::Button, Section::Downloads))
            };
            emit.send(msg, window, cx);
        })
        .map(|this| {
            if draggable {
                crate::primitives::file_drag::drags_file_past(
                    this,
                    &download.path,
                    download.file,
                    c.host
                        .file_icon(&download.path, crate::primitives::file_drag::FILE_DRAG_ICON),
                    FILE_DRAG_START,
                )
            } else {
                this
            }
        })
        .child(thumb(c, download, exists, done))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .child(
                    TextRole::Body
                        .apply(div())
                        .flex()
                        .min_w_0()
                        .text_color(name_color)
                        .child(
                            div()
                                .min_w_0()
                                .flex_shrink(1.0)
                                .truncate()
                                .child(SharedString::from(name.head)),
                        )
                        .when(!name.kept.is_empty(), |this| {
                            this.child(div().flex_none().child(SharedString::from(name.kept)))
                        }),
                )
                .when(running, |this| {
                    this.child(div().my(px(PROGRESS_GAP)).child(progress_bar(
                        progress.max(crate::library::downloads::PROGRESS_MIN),
                        p.progress_track.opacity(opacity::DIMMED),
                        if download.paused {
                            p.text_tertiary
                        } else {
                            p.accent
                        },
                    )))
                })
                .child(
                    div()
                        .text_size(px(small))
                        .line_height(px(crate::primitives::tokens::line_height::caption()))
                        .text_color(meta_color)
                        .truncate()
                        .child(SharedString::from(meta)),
                ),
        )
        .when(blocked, |this| {
            this.child(
                div()
                    .flex()
                    .flex_none()
                    .child(inline_button(
                        c,
                        format!("library-hover-keep:{id}"),
                        Icon::CheckCircleFill,
                        "checkmark.circle.fill",
                        "Keep",
                        Msg::Download {
                            id: id.clone(),
                            command: DownloadCommand::Keep,
                        },
                    ))
                    .child(inline_button(
                        c,
                        format!("library-hover-discard:{id}"),
                        Icon::XMark,
                        "xmark.circle.fill",
                        "Discard",
                        Msg::Download {
                            id: id.clone(),
                            command: DownloadCommand::Cancel,
                        },
                    )),
            )
        });
    row.into_any_element()
}

fn inline_button(
    c: &Chrome,
    id: String,
    glyph: Icon,
    symbol: &'static str,
    title: &'static str,
    msg: Msg,
) -> AnyElement {
    IconButton::new(SharedString::from(id), glyph, c.p)
        .symbol_name(symbol)
        .square(BUTTON, 6.0)
        .glyph(BUTTON_GLYPH)
        .color(c.p.text_secondary)
        .tooltip(title, c.p)
        .label(title)
        .on_click(c.emit.click(msg))
        .into_any_element()
}
