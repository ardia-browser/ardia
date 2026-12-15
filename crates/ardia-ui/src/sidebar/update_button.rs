use std::time::Duration;

use crate::scale::px;
use ardia_theme::SelectedTabGlow;
use gpui::{
    Animation, AnimationExt, AnyElement, FontWeight, IntoElement, MouseButton, ParentElement,
    SharedString, Styled, div, prelude::*, relative,
};

use crate::host::{PendingUpdate, UpdateStage};
use crate::primitives::a11y::Accessible;
use crate::primitives::controls::tooltip;
use crate::primitives::icons::{Icon, icon};
use crate::primitives::outer_glow::outer_glow;
use crate::settings::updates::{format_update_bytes, format_update_transfer};
use crate::sidebar::row_look;
use crate::window::chrome::Chrome;

pub const HEIGHT: f32 = 28.0;
pub const PAD_X: f32 = 11.0;
pub const LABEL: &str = "Update";
pub const UPDATING_LABEL: &str = "Updating…";
pub const LABEL_SIZE: f32 = 12.0;
pub const GAP: f32 = 4.0;
pub const APPEAR: Duration = Duration::from_millis(240);

pub const GLYPH: f32 = 13.0;
const PROGRESS_GLYPH: f32 = 11.0;
const PROGRESS_GAP: f32 = 4.0;
const PROGRESS_BAR_HEIGHT: f32 = 2.0;
const PROGRESS_BAR_BOTTOM: f32 = 1.5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fit {
    Label,
    Icon,
}

pub fn fit_for(room: f32, label_slot: f32, keep: f32) -> Fit {
    if room - label_slot >= keep {
        Fit::Label
    } else {
        Fit::Icon
    }
}

pub fn width(c: &Chrome, fit: Fit) -> f32 {
    pending(c).map_or(0.0, |update| match fit {
        Fit::Label => label_width(c, &update) + 2.0 * PAD_X,
        Fit::Icon => HEIGHT,
    })
}

pub fn slot(c: &Chrome, fit: Fit) -> f32 {
    let shown = width(c, fit);
    if shown > 0.0 { shown + GAP } else { 0.0 }
}

fn label_width(c: &Chrome, update: &PendingUpdate) -> f32 {
    if update.in_progress() {
        if update.progress().is_some() {
            c.points(LABEL_SIZE) * 3.8
        } else {
            c.points(LABEL_SIZE) * 4.8
        }
    } else {
        c.points(LABEL_SIZE) * 3.5
    }
}

pub fn pending(c: &Chrome) -> Option<PendingUpdate> {
    c.host.pending_update()
}

pub fn label_text(update: &PendingUpdate) -> String {
    if update.in_progress() {
        match update.progress() {
            Some(progress) => format!("{}%", (progress * 100.0).round() as u8),
            None => UPDATING_LABEL.to_owned(),
        }
    } else {
        LABEL.to_owned()
    }
}

pub fn tip(update: &PendingUpdate) -> String {
    match update.stage {
        UpdateStage::Downloading {
            received,
            total: Some(total),
        } if total > 0 => {
            let pct = (update.progress().unwrap_or(0.0) * 100.0).round() as u8;
            let transfer = format_update_transfer(received, total, "/");
            format!("Downloading Ardia {} ({pct}% · {transfer})", update.version)
        }
        UpdateStage::Downloading { received, .. } if received > 0 => {
            format!(
                "Downloading Ardia {} ({})",
                update.version,
                format_update_bytes(received)
            )
        }
        UpdateStage::Downloading { .. } => format!("Downloading Ardia {}…", update.version),
        UpdateStage::Extracting {
            progress: Some(progress),
        } => {
            let pct = (progress.clamp(0.0, 1.0) * 100.0).round() as u8;
            format!("Preparing Ardia {} ({pct}%)", update.version)
        }
        UpdateStage::Extracting { progress: None } => {
            format!("Preparing Ardia {}…", update.version)
        }
        UpdateStage::Ready => format!("Relaunch to update to {}", update.version),
        UpdateStage::Available if update.downloaded => {
            format!("Relaunch to update to {}", update.version)
        }
        UpdateStage::Available => format!("Update to {}", update.version),
    }
}

pub fn appear_level(delta: f32) -> f32 {
    let t = delta.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

pub fn update_button(c: &Chrome, fit: Fit) -> Option<AnyElement> {
    let update = pending(c)?;
    let p = c.p;
    let radius = row_look::chrome_radius();
    let in_progress = update.in_progress();
    let progress = update.progress();
    let glow = row_look::glow_shadows(c.look.theme.selected_tab_glow(SelectedTabGlow::Full));
    let hairline = row_look::Hairline {
        top: p.tab_selected_border,
        bottom: p.tab_selected_border_bottom,
        width: ardia_theme::layout::sidebar::ROW_SELECTED_HAIRLINE,
    };
    let host = c.host.clone();
    let key = SharedString::from(format!("update-button-appear:{}", update.version));
    let label = label_text(&update);
    let label_color = if in_progress { p.text } else { p.text_selected };
    let progress_fill = in_progress.then(|| {
        let fraction = progress.unwrap_or(0.0).clamp(0.0, 1.0);
        div()
            .debug_selector(|| "update-button-progress".into())
            .absolute()
            .inset_0()
            .rounded(px(radius))
            .overflow_hidden()
            .when(fraction > 0.0, |this| {
                this.child(
                    div()
                        .h_full()
                        .w(relative(fraction))
                        .rounded_l(px(radius))
                        .when(fraction >= 0.96, |this| this.rounded(px(radius)))
                        .bg(p.tab_selected),
                )
            })
            .child(
                div()
                    .absolute()
                    .left(px(radius * 0.5))
                    .right(px(radius * 0.5))
                    .bottom(px(PROGRESS_BAR_BOTTOM))
                    .h(px(PROGRESS_BAR_HEIGHT))
                    .rounded_full()
                    .bg(p.progress_track)
                    .overflow_hidden()
                    .when(fraction > 0.0, |this| {
                        this.child(
                            div()
                                .h_full()
                                .w(relative(fraction))
                                .rounded_full()
                                .bg(p.accent),
                        )
                    }),
            )
    });
    Some(
        div()
            .id("update-button")
            .debug_selector(|| "update-button".into())
            .a11y_button(tip(&update))
            .flex_none()
            .relative()
            .h(px(HEIGHT))
            .when(fit == Fit::Label, |this| this.px(px(PAD_X)))
            .when(fit == Fit::Icon, |this| this.w(px(HEIGHT)))
            .rounded(px(radius))
            .bg(if in_progress {
                p.control
            } else {
                p.tab_selected
            })
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .children(progress_fill)
            .child(crate::sidebar::tab_row::row_hairline(hairline))
            .when(!in_progress, |this| {
                this.child(outer_glow(px(radius), glow))
            })
            .when(fit == Fit::Label, |this| {
                this.child(
                    div()
                        .relative()
                        .flex()
                        .items_center()
                        .justify_center()
                        .gap(px(PROGRESS_GAP))
                        .when(in_progress && progress.is_some(), |this| {
                            this.child(icon(Icon::ArrowDown, PROGRESS_GLYPH, label_color))
                        })
                        .child(
                            div()
                                .text_size(px(c.points(LABEL_SIZE)))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(label_color)
                                .whitespace_nowrap()
                                .child(label),
                        ),
                )
            })
            .when(fit == Fit::Icon, |this| {
                this.child(div().relative().child(icon(
                    if in_progress {
                        Icon::ArrowDown
                    } else {
                        Icon::ArrowUp
                    },
                    GLYPH,
                    label_color,
                )))
            })
            .active(|style| style.opacity(0.78))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(move |_, _, cx| {
                if in_progress {
                    crate::settings::request_pane(crate::settings::rows::Pane::General, cx);
                    host.open_utility_window(crate::host::UtilityWindowKind::Settings);
                } else {
                    host.update_command(crate::host::UpdateCommand::Install);
                }
            })
            .tooltip(tooltip(SharedString::from(tip(&update)), c.p))
            .with_animation(
                gpui::ElementId::Name(key),
                Animation::new(APPEAR),
                |button, delta| button.opacity(appear_level(delta)),
            )
            .into_any_element(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tip_says_what_a_click_does() {
        let ready = PendingUpdate::ready("0.2.51 Nightly 2");
        assert_eq!(tip(&ready), "Relaunch to update to 0.2.51 Nightly 2");
        let found = PendingUpdate::available("0.2.51 Nightly 2");
        assert_eq!(tip(&found), "Update to 0.2.51 Nightly 2");
        let downloading = PendingUpdate::downloading("0.2.53", 38_400_000, Some(91_200_000));
        assert_eq!(
            tip(&downloading),
            "Downloading Ardia 0.2.53 (42% · 38.4 / 91.2 MB)"
        );
        assert_eq!(label_text(&downloading), "42%");
        let unknown = PendingUpdate::downloading("0.2.53", 0, None);
        assert_eq!(tip(&unknown), "Downloading Ardia 0.2.53…");
        assert_eq!(label_text(&unknown), "Updating…");
        let extracting = PendingUpdate::extracting("0.2.53", Some(0.65));
        assert_eq!(tip(&extracting), "Preparing Ardia 0.2.53 (65%)");
        assert_eq!(label_text(&extracting), "65%");
    }

    #[test]
    fn the_label_gives_way_to_an_icon_when_the_room_runs_out() {
        assert_eq!(fit_for(200.0, 70.0, 32.0), Fit::Label);
        assert_eq!(fit_for(102.0, 70.0, 32.0), Fit::Label);
        assert_eq!(fit_for(101.0, 70.0, 32.0), Fit::Icon);
        assert_eq!(fit_for(32.0, 70.0, 0.0), Fit::Icon);
    }

    #[test]
    fn the_button_fades_in_once_with_no_overshoot() {
        let levels: Vec<f32> = (0..=20).map(|i| appear_level(i as f32 / 20.0)).collect();
        assert_eq!(levels.first(), Some(&0.0));
        assert_eq!(levels.last(), Some(&1.0));
        assert!(levels.windows(2).all(|w| w[1] >= w[0]));
        assert!(levels.iter().all(|level| (0.0..=1.0).contains(level)));
        assert_eq!(appear_level(7.0), 1.0);
    }
}
