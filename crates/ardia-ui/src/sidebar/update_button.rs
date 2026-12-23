use std::time::Duration;

use crate::scale::px;
use ardia_theme::tokens::space;
use gpui::{
    Animation, AnimationExt, AnyElement, IntoElement, ParentElement, SharedString, Styled, div,
    prelude::*,
};

use crate::content::load_fill::{FLOOR as LOAD_FILL_FLOOR, FieldLoadFill, filled_at};
use crate::host::{PendingUpdate, UpdateNotice, UpdateStage};
use crate::primitives::controls::{IconButton, PushButton, PushTint, tooltip};
use crate::primitives::glass::{GlassLook, GlassState};
use crate::primitives::glass_states::GlassStates;
use crate::primitives::icons::{Icon, icon};
use crate::primitives::shapes::dot;
use crate::primitives::tokens::type_size;
use crate::settings::updates::{format_update_bytes, format_update_transfer};
use crate::sidebar::update_close::{self, Flight};
use crate::sidebar::{row_look, update_row};
use crate::window::chrome::Chrome;

pub const HEIGHT: f32 = crate::primitives::controls::PUSH_HEIGHT;
pub const ICON_BOX: f32 = ardia_theme::tokens::icon_button::TOOLBAR.box_size;
pub const PAD_X: f32 = ardia_theme::tokens::space::ML;
pub const LABEL: &str = "Update";
pub const GAP: f32 = ardia_theme::tokens::space::XS;
pub const APPEAR: Duration = ardia_theme::motion::duration::SLOW;

pub const GLYPH: f32 = crate::primitives::controls::ROW_GLYPH;
const FOLDED_GLYPH: f32 = ardia_theme::tokens::icon_button::TOOLBAR.glyph;
const DOWNLOAD_FILL_SHARE: f32 = 0.85;
const LETTER_WIDTH: f32 = 3.5 / 6.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fit {
    Label,
    Icon,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Spot {
    Sidebar,
    Bar,
}

pub fn shown(c: &Chrome, spot: Spot) -> Option<UpdateNotice> {
    let notice = c.host.update_notice()?;
    let folded = notice == UpdateNotice::Ready { closed: true };
    (spot == Spot::Bar || folded).then_some(notice)
}

fn fit_of(notice: UpdateNotice, fit: Fit) -> Fit {
    if notice == (UpdateNotice::Ready { closed: true }) {
        Fit::Icon
    } else {
        fit
    }
}

pub fn label_text(notice: UpdateNotice) -> String {
    let title = match notice {
        UpdateNotice::Available => LABEL,
        _ => update_row::title(notice, false),
    };
    match update_row::percent(notice) {
        Some(percent) => format!("{title} {percent}"),
        None => title.to_owned(),
    }
}

fn label_letters(notice: UpdateNotice) -> usize {
    let widest = match notice {
        UpdateNotice::Downloading {
            progress: Some(_),
            restarts,
        } => UpdateNotice::Downloading {
            progress: Some(1.0),
            restarts,
        },
        _ => notice,
    };
    label_text(widest).chars().count()
}

pub fn width(c: &Chrome, spot: Spot, fit: Fit) -> f32 {
    shown(c, spot).map_or(0.0, |notice| match fit_of(notice, fit) {
        Fit::Label => {
            c.points(type_size::small()) * LETTER_WIDTH * label_letters(notice) as f32 + 2.0 * PAD_X
        }
        Fit::Icon => ICON_BOX,
    })
}

pub fn slot(c: &Chrome, spot: Spot, fit: Fit) -> f32 {
    let shown = width(c, spot, fit);
    if shown > 0.0 { shown + GAP } else { 0.0 }
}

pub fn pending(c: &Chrome) -> Option<PendingUpdate> {
    c.host.pending_update()
}

pub fn fill_progress(update: &PendingUpdate, width: f32) -> f32 {
    let stage_fraction = match update.stage {
        UpdateStage::Downloading { .. } => {
            update.progress().map_or(0.0, |p| p * DOWNLOAD_FILL_SHARE)
        }
        UpdateStage::Extracting { progress } => {
            DOWNLOAD_FILL_SHARE
                + progress.unwrap_or(0.0).clamp(0.0, 1.0) * (1.0 - DOWNLOAD_FILL_SHARE)
        }
        UpdateStage::Ready => 1.0,
        UpdateStage::Available => 0.0,
    };
    let ceiling = filled_at(1.0, width);
    LOAD_FILL_FLOOR + (ceiling - LOAD_FILL_FLOOR) * stage_fraction.clamp(0.0, 1.0)
}

pub fn glass_states(in_progress: bool) -> GlassStates {
    if in_progress {
        GlassStates::TILE
    } else {
        GlassStates {
            rest: Some(GlassState::Lit),
            lit: GlassState::Pressed,
            pressed: Some(GlassState::Active),
        }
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

pub fn update_button(c: &Chrome, spot: Spot, fit: Fit) -> Option<AnyElement> {
    let notice = shown(c, spot)?;
    Some(appearing(button(c, fit_of(notice, fit), notice), false))
}

pub fn corner_button(c: &Chrome, flight: Option<Flight>) -> Option<AnyElement> {
    let notice = shown(c, Spot::Sidebar)?;
    Some(appearing(
        folded_button(c, notice, flight),
        flight.is_some(),
    ))
}

fn appearing(button: gpui::Stateful<gpui::Div>, arrives: bool) -> AnyElement {
    button
        .with_animation(
            "update-button-appear",
            Animation::new(APPEAR),
            move |button, delta| {
                let level = appear_level(delta);
                if level < 1.0 && !arrives {
                    button.opacity(level)
                } else {
                    button
                }
            },
        )
        .into_any_element()
}

pub fn update_button_shown(c: &Chrome, spot: Spot, fit: Fit, level: f32) -> Option<AnyElement> {
    let notice = shown(c, spot)?;
    Some(
        button(c, fit_of(notice, fit), notice)
            .when(level < 1.0, |button| button.opacity(level.max(0.0)))
            .into_any_element(),
    )
}

pub fn prepare_on_hover(c: &Chrome, notice: UpdateNotice) -> impl Fn() + 'static {
    let ready = matches!(notice, UpdateNotice::Ready { .. });
    let host = (cfg!(target_os = "macos") && ready).then(|| c.host.clone());
    move || {
        if let Some(host) = &host {
            host.update_command(crate::host::UpdateCommand::PrepareInstall);
        }
    }
}

fn folded_button(
    c: &Chrome,
    notice: UpdateNotice,
    flight: Option<Flight>,
) -> gpui::Stateful<gpui::Div> {
    let hint = SharedString::from(update_row::hint(c, notice));
    let show_tip = tooltip(hint.clone(), c.p);
    let prepare = prepare_on_hover(c, notice);
    let act = update_row::press(c, notice);
    IconButton::toolbar_surface(
        "update-button",
        hint,
        ICON_BOX,
        ardia_theme::tokens::radius::toolbar(),
        false,
        c.p,
    )
    .debug_selector(|| "update-button".into())
    .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
    .on_click(move |_, window, cx| act(window, cx))
    .child(match flight {
        Some(flight) => update_close::flying_mark(flight, FOLDED_GLYPH, c.p.downloads_tint),
        None => icon(Icon::Reload, FOLDED_GLYPH, c.p.downloads_tint).into_any_element(),
    })
    .child(
        div()
            .debug_selector(|| "update-button-dot".into())
            .absolute()
            .top(px(space::XS))
            .right(px(space::XS))
            .child(match flight {
                Some(_) => update_close::landing_dot(c.p.form_accent),
                None => dot(space::S, c.p.form_accent).into_any_element(),
            }),
    )
    .tooltip(move |window, cx| {
        prepare();
        show_tip(window, cx)
    })
}

fn button(c: &Chrome, fit: Fit, notice: UpdateNotice) -> gpui::Stateful<gpui::Div> {
    if notice == (UpdateNotice::Ready { closed: true }) {
        return folded_button(c, notice, None);
    }
    let radius = match fit {
        Fit::Label => row_look::chrome_radius(),
        Fit::Icon => ardia_theme::tokens::radius::toolbar(),
    };
    let in_progress = matches!(
        notice,
        UpdateNotice::Downloading { .. } | UpdateNotice::Preparing { .. }
    );
    let ready = matches!(notice, UpdateNotice::Ready { .. });
    let (button_width, button_height) = match fit {
        Fit::Label => (width(c, Spot::Bar, fit), HEIGHT),
        Fit::Icon => (ICON_BOX, ICON_BOX),
    };
    let tint = if GlassLook::of_look(c.look).controls && !ready {
        PushTint::Glass {
            states: glass_states(in_progress),
            ink: c.p.text,
        }
    } else {
        update_row::tint(c, notice)
    };
    let ink = tint.ink();
    let hint = SharedString::from(update_row::hint(c, notice));
    let show_tip = tooltip(hint.clone(), c.p);
    let prepare = prepare_on_hover(c, notice);
    let progress = pending(c).map_or(0.0, |update| fill_progress(&update, button_width));
    let act = update_row::press(c, notice);
    PushButton::tinted(
        "update-button",
        hint,
        tint,
        radius,
        c.look,
        move |_, window, cx| act(window, cx),
    )
    .debug_selector(|| "update-button".into())
    .flex_none()
    .when(fit == Fit::Label, |this| this.min_w(px(button_width)))
    .when(fit == Fit::Icon, |this| {
        this.w(px(button_width)).h(px(button_height))
    })
    .when(in_progress || ready, |this| {
        this.child(
            div()
                .debug_selector(|| "update-button-progress".into())
                .absolute()
                .inset_0()
                .rounded(px(radius))
                .overflow_hidden()
                .child(FieldLoadFill {
                    id: "update-button-load".into(),
                    loading: in_progress,
                    progress,
                    width: button_width,
                    height: button_height,
                    color: crate::content::toolbar::field_load_color(c),
                    radius,
                }),
        )
    })
    .when(fit == Fit::Label, |this| {
        this.child(PushButton::tinted_label(label_text(notice), |points| {
            c.points(points)
        }))
    })
    .when(fit == Fit::Icon, |this| {
        this.child(div().relative().child(update_row::mark(c, notice, ink)))
    })
    .tooltip(move |window, cx| {
        prepare();
        show_tip(window, cx)
    })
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
        let unknown = PendingUpdate::downloading("0.2.53", 0, None);
        assert_eq!(tip(&unknown), "Downloading Ardia 0.2.53…");
        let extracting = PendingUpdate::extracting("0.2.53", Some(0.65));
        assert_eq!(tip(&extracting), "Preparing Ardia 0.2.53 (65%)");
    }

    #[test]
    fn fill_progress_advances_monotonically_from_download_through_extract() {
        let width = 64.0;
        let samples = [
            PendingUpdate::downloading("0.2.53", 0, None),
            PendingUpdate::downloading("0.2.53", 0, Some(100)),
            PendingUpdate::downloading("0.2.53", 42, Some(100)),
            PendingUpdate::downloading("0.2.53", 100, Some(100)),
            PendingUpdate::extracting("0.2.53", None),
            PendingUpdate::extracting("0.2.53", Some(0.5)),
            PendingUpdate::extracting("0.2.53", Some(1.0)),
            PendingUpdate::ready("0.2.53"),
        ];
        let values: Vec<f32> = samples
            .iter()
            .map(|update| fill_progress(update, width))
            .collect();
        let ceiling = filled_at(1.0, width);
        assert!((values[0] - LOAD_FILL_FLOOR).abs() < 1e-5);
        assert!((values[6] - ceiling).abs() < 1e-5);
        assert!((values[7] - ceiling).abs() < 1e-5);
        assert!(values.windows(2).all(|w| w[1] >= w[0] - 1e-6));
        assert!(values[2] > values[1]);
        assert!(values[3] > values[2]);
        assert!(values[5] > values[4]);
        assert!(values[6] > values[5]);
    }

    #[test]
    fn glass_states_lift_when_ready_and_stay_calm_while_loading() {
        assert_eq!(glass_states(true), GlassStates::TILE);
        let ready = glass_states(false);
        assert_eq!(ready.rest, Some(GlassState::Lit));
        assert_eq!(ready.lit, GlassState::Pressed);
        assert_eq!(ready.pressed, Some(GlassState::Active));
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
