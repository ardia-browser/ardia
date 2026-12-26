use std::sync::Arc;

use ardia_state::TabId;
use ardia_state::tabs::Tab;
use ardia_theme::tokens::{opacity, radius, space};
use gpui::{
    AnyElement, App, Hsla, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, Window, div, prelude::*,
};

use crate::HostCommand;
use crate::host::UiHost;
use crate::host_data::MediaCapture;
use crate::media::call::{CallControl, CallMute};
use crate::media::mini_player::{mute_title, muted, pip_control, toggle_mute};
use crate::media::session::NowPlaying;
use crate::media::sidebar_player::{CALL_HOLDS, CLOSE_HOLD, PIP_HOLD, PLAY_HOLDS, keyboard_button};
use crate::primitives::a11y::Accessible;
use crate::primitives::controls::IconButton;
use crate::primitives::controls::tooltip;
use crate::primitives::icons::Icon;
use crate::scale::px;
use crate::window::chrome::Chrome;

pub const CARD_BUTTON: f32 = 24.0;
const CARD_GLYPH: f32 = 12.0;
pub const DEVICE_GAP: f32 = space::XS;
const GROUP_GAP: f32 = space::L;
pub const CAPTURE_DOT: f32 = 7.0;
const RING: f32 = 1.5;
const LEGIBLE_RED_ON_DARK: f32 = 0.7;
const LEGIBLE_RED_ON_LIGHT: f32 = 0.42;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CallButton {
    pub control: CallControl,
    pub slot: &'static str,
    pub icon: &'static str,
    pub tip: &'static str,
    pub off: bool,
}

pub fn device_buttons(capture: MediaCapture, mute: Option<CallMute>) -> Vec<CallButton> {
    let Some(mute) = mute else {
        return Vec::new();
    };
    let camera = (capture.camera || mute.camera).then_some(CallButton {
        control: CallControl::Camera,
        slot: "call-camera",
        icon: if mute.camera {
            "video.slash.fill"
        } else {
            "video.fill"
        },
        tip: if mute.camera {
            "Turn On Camera"
        } else {
            "Turn Off Camera"
        },
        off: mute.camera,
    });
    let microphone = (capture.microphone || mute.microphone).then_some(CallButton {
        control: CallControl::Microphone,
        slot: "call-microphone",
        icon: if mute.microphone {
            "mic.slash.fill"
        } else {
            "mic.fill"
        },
        tip: if mute.microphone {
            "Unmute Microphone"
        } else {
            "Mute Microphone"
        },
        off: mute.microphone,
    });
    [camera, microphone].into_iter().flatten().collect()
}

pub fn leave_button(now: &NowPlaying) -> Option<CallButton> {
    now.hang_up.map(|_| CallButton {
        control: CallControl::HangUp,
        slot: "call-hang-up",
        icon: "phone.down.fill",
        tip: "Leave Call",
        off: false,
    })
}

pub fn resting_button(capture: MediaCapture, mute: Option<CallMute>) -> Option<CallButton> {
    let devices = device_buttons(capture, mute);
    devices
        .iter()
        .find(|button| button.control == CallControl::Microphone)
        .or(devices.first())
        .copied()
}

pub fn press_count(control: CallControl) -> &'static str {
    match control {
        CallControl::Microphone => "media_card_call_microphone_mutes",
        CallControl::Camera => "media_card_call_camera_mutes",
        CallControl::HangUp => "media_card_call_hang_ups",
    }
}

fn off_note(control: CallControl) -> Option<&'static str> {
    match control {
        CallControl::Microphone => Some("Muted by Ardia. The site still sees the microphone on."),
        CallControl::Camera => Some("Turned off by Ardia. The site still sees the camera on."),
        CallControl::HangUp => None,
    }
}

pub fn capturing(capture: MediaCapture, mute: CallMute) -> bool {
    (capture.microphone && !mute.microphone) || (capture.camera && !mute.camera)
}

pub fn capture_label(capture: MediaCapture, mute: CallMute) -> &'static str {
    let microphone = capture.microphone && !mute.microphone;
    let camera = capture.camera && !mute.camera;
    match (microphone, camera, capture.microphone, capture.camera) {
        (true, true, _, _) => "Using Your Microphone and Camera",
        (true, false, _, _) => "Using Your Microphone",
        (false, true, _, _) => "Using Your Camera",
        (false, false, true, true) => "Microphone and Camera Muted by Ardia",
        (false, false, true, false) => "Microphone Muted by Ardia",
        (false, false, false, true) => "Camera Turned Off by Ardia",
        (false, false, false, false) => "On a Call",
    }
}

pub fn call_status(mute: CallMute, sound_off: bool) -> Option<&'static str> {
    match (mute.microphone, mute.camera, sound_off) {
        (false, false, false) => None,
        (true, false, false) => Some("Mic off"),
        (false, true, false) => Some("Cam off"),
        (false, false, true) => Some("Sound off"),
        (true, true, false) => Some("Mic & cam off"),
        (true, false, true) => Some("Mic & sound off"),
        (false, true, true) => Some("Cam & sound off"),
        (true, true, true) => Some("All muted"),
    }
}

pub fn call_mute(c: &Chrome, tab: &TabId) -> Option<CallMute> {
    c.host.media_session(tab).and_then(|session| session.call)
}

pub fn call_hold(control: CallControl) -> usize {
    match control {
        CallControl::HangUp => CALL_HOLDS[0],
        CallControl::Camera => CALL_HOLDS[1],
        CallControl::Microphone => CALL_HOLDS[2],
    }
}

pub fn shown_controls(c: &Chrome, tab: &TabId, now: &NowPlaying) -> Vec<CallControl> {
    device_buttons(c.host.media_access(tab), call_mute(c, tab))
        .into_iter()
        .chain(leave_button(now))
        .map(|button| button.control)
        .collect()
}

pub fn gone_holds(call: Option<&[CallControl]>, pip: bool, close: bool) -> Vec<usize> {
    let mut gone: Vec<usize> = match call {
        Some(shown) => {
            let kept: Vec<usize> = shown.iter().copied().map(call_hold).collect();
            CALL_HOLDS
                .into_iter()
                .filter(|index| !kept.contains(index))
                .chain(PLAY_HOLDS)
                .collect()
        }
        None => CALL_HOLDS.to_vec(),
    };
    gone.extend((!pip).then_some(PIP_HOLD));
    gone.extend((!close).then_some(CLOSE_HOLD));
    gone
}

fn press(
    host: &Arc<dyn UiHost>,
    tab: &TabId,
    control: CallControl,
) -> impl Fn(&mut Window, &mut App) + 'static {
    let host = Arc::clone(host);
    let tab = tab.clone();
    move |_, _| {
        ardia_telemetry::counts::count(press_count(control));
        host.send(HostCommand::Call(tab.clone(), control));
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Ink {
    Live,
    Off,
    Alert,
}

pub struct Fills {
    pub rest: Hsla,
    pub hover: Hsla,
    pub pressed: Hsla,
}

fn shade(color: Hsla, by: f32) -> Hsla {
    Hsla {
        l: color.l * by,
        ..color
    }
}

fn legible_red(c: &Chrome) -> Hsla {
    let red = c.p.destructive;
    Hsla {
        l: if c.p.dark {
            red.l.max(LEGIBLE_RED_ON_DARK)
        } else {
            red.l.min(LEGIBLE_RED_ON_LIGHT)
        },
        a: 1.0,
        ..red
    }
}

impl Ink {
    pub fn of(button: CallButton) -> Ink {
        match (button.control, button.off) {
            (CallControl::HangUp, _) => Ink::Alert,
            (_, true) => Ink::Off,
            (_, false) => Ink::Live,
        }
    }

    pub fn glyph(self, c: &Chrome) -> Hsla {
        match self {
            Ink::Live => c.p.icon,
            Ink::Off => c.p.on_go,
            Ink::Alert => c.p.on_accent,
        }
    }

    pub fn fills(self, c: &Chrome) -> Fills {
        match self {
            Ink::Live => Fills {
                rest: c.p.toolbar_hover.opacity(opacity::MUTED),
                hover: c.p.toolbar_hover,
                pressed: c.p.toolbar_pressed,
            },
            Ink::Off => Fills {
                rest: c.p.go,
                hover: c.p.go_hover,
                pressed: c.p.go_pressed,
            },
            Ink::Alert => {
                let red = Hsla {
                    a: 1.0,
                    ..c.p.destructive
                };
                Fills {
                    rest: red,
                    hover: shade(red, 0.92),
                    pressed: shade(red, 0.84),
                }
            }
        }
    }
}

pub struct Face {
    pub icon: &'static str,
    pub tip: &'static str,
    pub note: Option<&'static str>,
    pub ink: Ink,
}

pub fn card_button(
    c: &Chrome,
    id: String,
    face: Face,
    enabled: bool,
    holds: Option<(String, usize)>,
    run: impl Fn(&mut Window, &mut App) + 'static,
) -> AnyElement {
    let Fills {
        rest,
        hover,
        pressed,
    } = face.ink.fills(c);
    let glyph = face.ink.glyph(c);
    let element_id = gpui::ElementId::from(gpui::SharedString::from(id.clone()));
    let button = IconButton::new(element_id.clone(), Icon::Play, c.p)
        .symbol(Arc::clone(c.host), face.icon)
        .square(CARD_BUTTON, radius::control())
        .glyph(CARD_GLYPH)
        .color(glyph)
        .disabled_color(glyph)
        .fills(hover, pressed)
        .toggled(Some(rest))
        .selector(id)
        .disabled(!enabled)
        .shrinks_on_press()
        .label(face.tip)
        .tooltip(face.note.unwrap_or(face.tip), c.p)
        .on_click(move |_, window, cx| run(window, cx));
    keyboard_button(c, element_id, button, enabled, holds)
}

fn call_face(button: CallButton) -> Face {
    Face {
        icon: button.icon,
        tip: button.tip,
        note: if button.off {
            off_note(button.control)
        } else {
            None
        },
        ink: Ink::of(button),
    }
}

fn call_button(
    c: &Chrome,
    id: String,
    tab: &Tab,
    button: CallButton,
    enabled: bool,
    motion_key: Option<&str>,
) -> AnyElement {
    card_button(
        c,
        id,
        call_face(button),
        enabled,
        motion_key.map(|key| (key.to_owned(), call_hold(button.control))),
        press(c.host, &tab.id, button.control),
    )
}

pub fn call_mute_button(c: &Chrome, key: &str, tab: &Tab, enabled: bool) -> AnyElement {
    let host = Arc::clone(c.host);
    let toggled = tab.clone();
    let off = muted(c, tab);
    card_button(
        c,
        format!("{key}:call-mute"),
        Face {
            icon: if off {
                "speaker.slash.fill"
            } else {
                "speaker.wave.2.fill"
            },
            tip: mute_title(c, tab),
            note: None,
            ink: if off { Ink::Off } else { Ink::Live },
        },
        enabled,
        None,
        move |_, _| {
            ardia_telemetry::counts::count("media_card_call_mutes");
            toggle_mute(&host, &toggled)
        },
    )
}

pub fn device_group(
    c: &Chrome,
    key: &str,
    tab: &Tab,
    enabled: bool,
    motion_key: Option<&str>,
) -> AnyElement {
    div()
        .flex_none()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(DEVICE_GAP))
        .children(
            device_buttons(c.host.media_access(&tab.id), call_mute(c, &tab.id))
                .into_iter()
                .map(|button| {
                    let id = format!("{key}:{}", button.slot);
                    call_button(c, id, tab, button, enabled, motion_key)
                }),
        )
        .into_any_element()
}

pub fn leave_call(
    c: &Chrome,
    key: &str,
    tab: &Tab,
    now: &NowPlaying,
    enabled: bool,
    motion_key: Option<&str>,
) -> Option<AnyElement> {
    leave_button(now).map(|button| {
        let id = format!("{key}:{}", button.slot);
        call_button(c, id, tab, button, enabled, motion_key)
    })
}

pub fn call_pip_button(
    c: &Chrome,
    key: &str,
    tab: &Tab,
    now: &NowPlaying,
    enabled: bool,
    motion_key: &str,
) -> Option<AnyElement> {
    let open = c.host.media_pip_open(&tab.id);
    (now.has_video || open).then(|| {
        let (icon, tip) = pip_control(open);
        let host = Arc::clone(c.host);
        let toggled = tab.id.clone();
        card_button(
            c,
            format!("{key}:pip"),
            Face {
                icon,
                tip,
                note: None,
                ink: Ink::Live,
            },
            enabled,
            Some((motion_key.to_owned(), PIP_HOLD)),
            move |_, _| host.send(HostCommand::ToggleMediaPip(toggled.clone())),
        )
    })
}

pub fn resting_call_button(c: &Chrome, key: &str, tab: &Tab, enabled: bool) -> AnyElement {
    match resting_button(c.host.media_access(&tab.id), call_mute(c, &tab.id)) {
        Some(button) => call_button(c, format!("{key}:call-resting"), tab, button, enabled, None),
        None => call_mute_button(c, key, tab, enabled),
    }
}

pub fn capture_dot(c: &Chrome, tab: &Tab) -> AnyElement {
    let capture = c.host.media_access(&tab.id);
    let mute = call_mute(c, &tab.id).unwrap_or_default();
    let red = legible_red(c);
    let label = capture_label(capture, mute);
    div()
        .id("capture")
        .a11y(crate::primitives::a11y::Role::Group, label)
        .flex_none()
        .size(px(CAPTURE_DOT))
        .rounded_full()
        .map(|this| {
            if capturing(capture, mute) {
                this.bg(red)
            } else {
                this.border(px(RING)).border_color(red)
            }
        })
        .tooltip(tooltip(label.into(), c.p))
        .into_any_element()
}

pub fn call_row(c: &Chrome, key: &str, tab: &Tab, now: &NowPlaying, enabled: bool) -> AnyElement {
    div()
        .flex_none()
        .flex()
        .flex_row()
        .items_center()
        .child(call_mute_button(c, key, tab, enabled))
        .children(
            leave_call(c, key, tab, now, enabled, None)
                .map(|leave| div().flex_none().ml(px(GROUP_GAP)).child(leave)),
        )
        .child(
            div()
                .flex_none()
                .ml(px(GROUP_GAP))
                .child(device_group(c, key, tab, enabled, None)),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn live(actions: &[&str]) -> NowPlaying {
        NowPlaying::sanitized(&json!({
            "playbackState": "playing",
            "actions": actions,
            "canHangUp": actions.contains(&"hangup"),
            "controllable": true,
        }))
        .unwrap()
    }

    fn both() -> MediaCapture {
        MediaCapture {
            camera: true,
            microphone: true,
            screen: false,
        }
    }

    fn mic_only() -> MediaCapture {
        MediaCapture {
            microphone: true,
            ..MediaCapture::default()
        }
    }

    fn controls(buttons: &[CallButton]) -> Vec<CallControl> {
        buttons.iter().map(|button| button.control).collect()
    }

    #[test]
    fn the_camera_sits_left_of_the_mic_so_the_mic_keeps_the_right_edge() {
        let none = Some(CallMute::default());
        assert_eq!(
            controls(&device_buttons(both(), none)),
            [CallControl::Camera, CallControl::Microphone]
        );
        assert_eq!(
            controls(&device_buttons(mic_only(), none)),
            [CallControl::Microphone]
        );
        assert_eq!(
            resting_button(both(), none).map(|button| button.control),
            Some(CallControl::Microphone),
            "the resting card offers the mic, under the same spot as the open card's mic"
        );
        let camera_only = MediaCapture {
            camera: true,
            ..MediaCapture::default()
        };
        assert_eq!(
            resting_button(camera_only, none).map(|button| button.control),
            Some(CallControl::Camera)
        );
        assert_eq!(resting_button(MediaCapture::default(), none), None);
    }

    #[test]
    fn a_tab_ardia_cannot_mute_offers_no_device_buttons() {
        assert!(device_buttons(both(), None).is_empty());
        assert_eq!(resting_button(both(), None), None);
    }

    #[test]
    fn leave_call_needs_the_pages_hang_up_action() {
        assert_eq!(leave_button(&live(&[])), None);
        assert_eq!(
            leave_button(&live(&["hangup"])).map(|button| button.tip),
            Some("Leave Call")
        );
    }

    #[test]
    fn a_backend_that_cannot_run_the_hang_up_action_offers_no_leave_call() {
        let listed_only = NowPlaying::sanitized(&json!({
            "playbackState": "playing",
            "actions": ["hangup"],
            "controllable": true,
        }))
        .unwrap();
        assert!(
            listed_only.is_call(MediaCapture::default()),
            "it is still a call"
        );
        assert_eq!(
            leave_button(&listed_only),
            None,
            "Linux, Windows and WebKit list the action but drop the command"
        );
    }

    #[test]
    fn a_muted_device_shows_off_and_stays_while_the_page_reopens_it() {
        let mute = CallMute {
            microphone: true,
            camera: true,
        };
        let buttons = device_buttons(MediaCapture::default(), Some(mute));
        assert_eq!(
            controls(&buttons),
            [CallControl::Camera, CallControl::Microphone]
        );
        assert!(buttons.iter().all(|button| button.off));
        assert_eq!(buttons[1].icon, "mic.slash.fill");
        assert_eq!(buttons[1].tip, "Unmute Microphone");
        assert_eq!(buttons[0].icon, "video.slash.fill");
        assert_eq!(buttons[0].tip, "Turn On Camera");
    }

    #[test]
    fn only_leave_call_is_red_a_muted_device_is_solid_neutral_and_a_live_one_washed() {
        let mute = CallMute {
            microphone: true,
            camera: false,
        };
        let mut buttons = device_buttons(both(), Some(mute));
        buttons.extend(leave_button(&live(&["hangup"])));
        let inks: Vec<Ink> = buttons.iter().map(|b| Ink::of(*b)).collect();
        assert_eq!(inks, vec![Ink::Live, Ink::Off, Ink::Alert]);
    }

    #[test]
    fn the_dot_rings_only_once_everything_the_tab_captures_is_muted() {
        let mic_muted = CallMute {
            microphone: true,
            camera: false,
        };
        assert!(capturing(both(), mic_muted), "the camera still sends");
        assert!(!capturing(mic_only(), mic_muted));
        assert_eq!(
            capture_label(both(), CallMute::default()),
            "Using Your Microphone and Camera"
        );
        assert_eq!(
            capture_label(mic_only(), mic_muted),
            "Microphone Muted by Ardia"
        );
        assert_eq!(
            capture_label(both(), mic_muted),
            "Using Your Camera",
            "with the mic muted, only the camera is named as live"
        );
    }

    #[test]
    fn the_status_names_what_is_off_in_one_vocabulary() {
        assert_eq!(call_status(CallMute::default(), false), None);
        assert_eq!(call_status(CallMute::default(), true), Some("Sound off"));
        let camera = CallMute {
            microphone: false,
            camera: true,
        };
        assert_eq!(call_status(camera, true), Some("Cam & sound off"));
        let both = CallMute {
            microphone: true,
            camera: true,
        };
        assert_eq!(call_status(both, false), Some("Mic & cam off"));
        assert_eq!(call_status(both, true), Some("All muted"));
    }
}
