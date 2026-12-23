use ardia_theme::layout::sidebar;
use ardia_theme::tokens::space;
use gpui::{
    Animation, AnimationExt, AnyElement, IntoElement, MouseButton, ParentElement, SharedString,
    Styled, div, prelude::*,
};

use crate::host::{UpdateCommand, UpdateNotice};
use crate::primitives::controls::{
    CloseButton, PANEL_CLOSE_BOX, PushButton, PushTint, spinner, tooltip,
};
use crate::primitives::glass::{GlassLook, GlassState};
use crate::primitives::glass_states::GlassStates;
use crate::primitives::gradient_fill::{GradientStop, gradient_fill};
use crate::primitives::icons::{Icon, icon};
use crate::primitives::tokens::typography::TextRole;
use crate::scale::px;
use crate::sidebar::footer;
use crate::sidebar::row_look;
use crate::sidebar::update_button::{self, APPEAR, GLYPH, appear_level};
use crate::sidebar::update_close;
use crate::window::chrome::Chrome;

const ABOVE: f32 = space::S;
const BELOW: f32 = sidebar::ROW_GAP;
const FILL_STRENGTH: f32 = 0.42;
const FILL_LIT_FROM_BELOW: [GradientStop; 2] = [(0.0, 0.6), (1.0, 1.0)];
const FILL_FRONT: f32 = space::XXXL;
const NARROW_BELOW: f32 = ardia_theme::layout::DEFAULT_SIDEBAR_WIDTH;
const BESIDE_DETAIL_BELOW: f32 = NARROW_BELOW + space::XXXL + space::S;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Glyph {
    Spinner,
    Symbol(Icon),
}

pub fn glyph(notice: UpdateNotice) -> Glyph {
    match notice {
        UpdateNotice::Checking
        | UpdateNotice::Downloading { progress: None, .. }
        | UpdateNotice::Preparing { .. }
        | UpdateNotice::Restarting => Glyph::Spinner,
        UpdateNotice::Available | UpdateNotice::Downloading { .. } => Glyph::Symbol(Icon::ArrowUp),
        UpdateNotice::UpToDate => Glyph::Symbol(Icon::Check),
        UpdateNotice::Ready { .. } => Glyph::Symbol(Icon::Reload),
        UpdateNotice::CheckFailed | UpdateNotice::DownloadFailed => Glyph::Symbol(Icon::Warning),
    }
}

pub fn title(notice: UpdateNotice, narrow: bool) -> &'static str {
    let fit = |full, short| if narrow { short } else { full };
    match notice {
        UpdateNotice::Checking => "Checking…",
        UpdateNotice::UpToDate => "Up to date",
        UpdateNotice::Available => fit("Update Ardia", "Update"),
        UpdateNotice::Downloading { restarts: true, .. }
        | UpdateNotice::Preparing { restarts: true } => fit("Restarts itself", "Restarts"),
        UpdateNotice::Downloading { .. } => "Downloading",
        UpdateNotice::Preparing { .. } => fit("Almost ready", "Preparing"),
        UpdateNotice::Ready { .. } => fit("Restart to Update", "Restart"),
        UpdateNotice::Restarting => "Restarting…",
        UpdateNotice::CheckFailed => fit("Couldn’t check", "No answer"),
        UpdateNotice::DownloadFailed => fit("Update stopped", "Stopped"),
    }
}

pub fn percent(notice: UpdateNotice) -> Option<String> {
    match notice {
        UpdateNotice::Downloading {
            progress: Some(progress),
            ..
        } => Some(format!("{}%", (progress * 100.0).round() as u8)),
        _ => None,
    }
}

pub fn filled(notice: UpdateNotice) -> Option<f32> {
    match notice {
        UpdateNotice::Downloading { progress, .. } => Some(progress.unwrap_or(0.0).clamp(0.0, 1.0)),
        UpdateNotice::Preparing { .. } => Some(1.0),
        _ => None,
    }
}

pub fn fill_fade(share: f32, width: f32) -> [GradientStop; 4] {
    let ahead = if width > 0.0 {
        (FILL_FRONT / width).min(1.0 - share)
    } else {
        0.0
    };
    let end = if share >= 1.0 { 1.0 } else { 0.0 };
    [(0.0, 1.0), (share, 1.0), (share + ahead, end), (1.0, end)]
}

pub fn retries(notice: UpdateNotice) -> bool {
    matches!(
        notice,
        UpdateNotice::CheckFailed | UpdateNotice::DownloadFailed
    )
}

pub fn shortened(notice: UpdateNotice, sidebar_width: f32) -> bool {
    let beside_detail = percent(notice).is_some() || retries(notice);
    sidebar_width < NARROW_BELOW || (beside_detail && sidebar_width < BESIDE_DETAIL_BELOW)
}

pub fn percent_fits(notice: UpdateNotice, sidebar_width: f32) -> bool {
    let room_for = match notice {
        UpdateNotice::Downloading { restarts: true, .. } => NARROW_BELOW,
        _ => BESIDE_DETAIL_BELOW,
    };
    sidebar_width >= room_for
}

pub fn detail(notice: UpdateNotice) -> &'static str {
    match notice {
        UpdateNotice::Checking => "Checking for updates",
        UpdateNotice::UpToDate => "You have the latest version",
        UpdateNotice::Available => "Download the update",
        UpdateNotice::Downloading { .. } => "Downloading the update",
        UpdateNotice::Preparing { .. } => "Preparing the update",
        UpdateNotice::Ready { .. } => "Restart to finish updating",
        UpdateNotice::Restarting => "Ardia is restarting",
        UpdateNotice::CheckFailed => "Ardia couldn’t check for updates. Click to try again",
        UpdateNotice::DownloadFailed => "The download didn’t finish. Click to try again",
    }
}

pub fn hint(c: &Chrome, notice: UpdateNotice) -> String {
    update_button::pending(c)
        .filter(|_| {
            !matches!(
                notice,
                UpdateNotice::Checking | UpdateNotice::Restarting | UpdateNotice::CheckFailed
            )
        })
        .map_or_else(
            || detail(notice).to_owned(),
            |update| update_button::tip(&update),
        )
}

pub fn press(
    c: &Chrome,
    notice: UpdateNotice,
) -> impl Fn(&mut gpui::Window, &mut gpui::App) + 'static {
    let host = c.host.clone();
    move |_, _| match notice {
        UpdateNotice::Checking | UpdateNotice::Restarting => {}
        UpdateNotice::UpToDate => host.update_command(UpdateCommand::CloseNotice),
        UpdateNotice::CheckFailed | UpdateNotice::DownloadFailed => {
            host.update_command(UpdateCommand::Check)
        }
        UpdateNotice::Available
        | UpdateNotice::Downloading { .. }
        | UpdateNotice::Preparing { .. }
        | UpdateNotice::Ready { .. } => host.update_command(UpdateCommand::Install),
    }
}

pub fn shown(c: &Chrome) -> Option<UpdateNotice> {
    c.host
        .update_notice()
        .filter(|notice| *notice != UpdateNotice::Ready { closed: true })
}

pub fn band(c: &Chrome) -> f32 {
    if shown(c).is_some() {
        ABOVE + sidebar::row_height() + BELOW
    } else {
        0.0
    }
}

pub fn tint(c: &Chrome, notice: UpdateNotice) -> PushTint {
    let p = c.p;
    match notice {
        UpdateNotice::Ready { .. } => PushTint::Solid {
            fill: p.text,
            ink: p.on_go,
        },
        _ if GlassLook::of_look(c.look).controls => PushTint::Glass {
            states: if matches!(notice, UpdateNotice::Checking | UpdateNotice::Restarting) {
                GlassStates::held(GlassState::Rest)
            } else {
                GlassStates::TILE
            },
            ink: p.text,
        },
        _ => PushTint::Solid {
            fill: p.control,
            ink: p.text,
        },
    }
}

pub fn mark(c: &Chrome, notice: UpdateNotice, ink: gpui::Hsla) -> AnyElement {
    match glyph(notice) {
        Glyph::Spinner => spinner(GLYPH, ink).into_any_element(),
        Glyph::Symbol(Icon::Warning) => {
            icon(Icon::Warning, GLYPH, c.p.panel_text.warning_glyph).into_any_element()
        }
        Glyph::Symbol(symbol) => icon(symbol, GLYPH, ink).into_any_element(),
    }
}

pub fn sized_text(c: &Chrome, role: TextRole) -> gpui::Div {
    let (size, line, _) = role.metrics();
    role.apply(div())
        .text_size(px(c.points(size)))
        .line_height(px(c.points(line)))
}

fn text_room(c: &Chrome) -> f32 {
    let (body, ..) = TextRole::BodyStrong.metrics();
    c.layout.sidebar_width * body / c.points(body)
}

pub fn shown_title(c: &Chrome, notice: UpdateNotice) -> SharedString {
    crate::i18n::shared(title(notice, shortened(notice, text_room(c))).into())
}

pub fn update_row(c: &Chrome) -> Option<AnyElement> {
    let notice = shown(c)?;
    let room = text_room(c);
    let narrow = room < NARROW_BELOW;
    let radius = row_look::chrome_radius();
    let height = sidebar::row_height();
    let width = c.layout.sidebar_width - 2.0 * sidebar::INSET;
    let tint = tint(c, notice);
    let ink = tint.ink();
    let hint = SharedString::from(hint(c, notice));
    let show_tip = tooltip(hint.clone(), c.p);
    let prepare = update_button::prepare_on_hover(c, notice);
    let act = press(c, notice);
    let trailing = if notice.closable() {
        PANEL_CLOSE_BOX + space::XS
    } else {
        space::ML
    };
    let button = PushButton::tinted(
        "update-row",
        hint,
        tint,
        radius,
        c.look,
        move |_, window, cx| act(window, cx),
    )
    .debug_selector(|| "update-row".into())
    .w_full()
    .h(px(height))
    .children(filled(notice).filter(|share| *share > 0.0).map(|share| {
        div()
            .debug_selector(|| "update-row-fill".into())
            .absolute()
            .inset_0()
            .child(
                gradient_fill(
                    crate::content::toolbar::field_load_color(c).opacity(FILL_STRENGTH),
                    &FILL_LIT_FROM_BELOW,
                )
                .fade(&fill_fade(share, width))
                .rounded_within(0.0, width, radius),
            )
    }))
    .child(
        div()
            .relative()
            .w_full()
            .min_w_0()
            .pl(px(sidebar::ROW_CONTENT_LEFT))
            .pr(px(trailing))
            .flex()
            .items_center()
            .gap(px(space::S))
            .child(
                div()
                    .debug_selector(|| "update-row-mark".into())
                    .flex_none()
                    .child(mark(c, notice, ink)),
            )
            .child(
                sized_text(c, TextRole::BodyStrong)
                    .debug_selector(|| "update-row-title".into())
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_color(ink)
                    .child(shown_title(c, notice)),
            )
            .children(
                percent(notice)
                    .filter(|_| percent_fits(notice, room))
                    .map(|percent| {
                        sized_text(c, TextRole::Supporting)
                            .flex_none()
                            .pr(px(space::S))
                            .text_color(c.p.text_secondary)
                            .child(SharedString::from(percent))
                    }),
            )
            .when(retries(notice) && !narrow, |this| {
                this.child(div().flex_none().pr(px(space::S)).child(icon(
                    Icon::Reload,
                    GLYPH,
                    c.p.text_secondary,
                )))
            }),
    )
    .tooltip(move |window, cx| {
        prepare();
        show_tip(window, cx)
    });
    let host = c.host.clone();
    let window = c.window.id.clone();
    let folds = matches!(notice, UpdateNotice::Ready { .. });
    let row_bottom = footer::footer_height(c) - band(c) + BELOW;
    Some(
        div()
            .flex_none()
            .h(px(ABOVE + height + BELOW))
            .pt(px(ABOVE))
            .child(
                div()
                    .relative()
                    .h(px(height))
                    .child(button)
                    .when(notice.closable(), |this| {
                        this.child(
                            div()
                                .absolute()
                                .top_0()
                                .bottom_0()
                                .right(px(space::S))
                                .flex()
                                .items_center()
                                .child(
                                    div()
                                        .debug_selector(|| "update-row-close".into())
                                        .occlude()
                                        .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                            cx.stop_propagation()
                                        })
                                        .child(
                                            CloseButton::new("update-row-close", c.p)
                                                .tooltip("Close")
                                                .color(ink)
                                                .on_click(move |_, _, cx| {
                                                    cx.stop_propagation();
                                                    if folds {
                                                        update_close::begin(
                                                            window.as_str(),
                                                            row_bottom,
                                                        );
                                                    }
                                                    host.update_command(UpdateCommand::CloseNotice);
                                                }),
                                        ),
                                ),
                        )
                    }),
            )
            .with_animation("update-row-appear", Animation::new(APPEAR), |row, delta| {
                let level = appear_level(delta);
                if level < 1.0 { row.opacity(level) } else { row }
            })
            .into_any_element(),
    )
}

pub fn above(c: &Chrome, foot: Option<AnyElement>) -> Option<AnyElement> {
    let Some(row) = update_row(c) else {
        return match update_close::fading_row(c) {
            Some(fading) => Some(
                div()
                    .flex_none()
                    .relative()
                    .child(fading)
                    .children(foot)
                    .into_any_element(),
            ),
            None => foot,
        };
    };
    Some(
        div()
            .debug_selector(|| "sidebar-footer-with-update".into())
            .flex_none()
            .flex()
            .flex_col()
            .child(row)
            .children(foot)
            .into_any_element(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_fill_reaches_the_share_it_reports_and_fades_just_past_it() {
        for share in [0.05, 0.5, 0.95, 1.0] {
            let stops = fill_fade(share, 200.0);
            assert_eq!(stops[1], (share, 1.0));
            assert!(stops[2].0 >= share && stops[2].0 <= 1.0 + f32::EPSILON);
        }
        assert_eq!(fill_fade(0.5, 200.0)[3], (1.0, 0.0));
        assert_eq!(fill_fade(1.0, 200.0)[3], (1.0, 1.0));
    }

    #[test]
    fn the_download_says_so_and_drops_its_percent_before_its_word() {
        let half = UpdateNotice::Downloading {
            progress: Some(0.5),
            restarts: false,
        };
        assert_eq!(title(half, true), "Downloading");
        assert_eq!(percent(half).as_deref(), Some("50%"));
        assert!(percent_fits(half, 256.0));
        assert!(!percent_fits(half, NARROW_BELOW));
    }
}
