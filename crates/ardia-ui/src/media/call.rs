use std::collections::HashMap;

use ardia_state::{BrowserState, TabId};

use crate::host_data::MediaCapture;
use crate::media::session::{MediaBook, NowPlaying, Playback, pinned_with_media_controls};

const CALL_ACTIONS: [&str; 3] = ["togglemicrophone", "togglecamera", "hangup"];
const HANG_UP_ACTION: &str = "hangup";
const MAX_CALL_FRAMES: usize = 16;
pub const CAPTURE_GAP_WINDOW_MS: f64 = 3_000.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CallControl {
    Microphone,
    Camera,
    HangUp,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CallMute {
    pub microphone: bool,
    pub camera: bool,
}

impl CallMute {
    pub fn any(self) -> bool {
        self.microphone || self.camera
    }

    pub fn toggled(self, control: CallControl) -> CallMute {
        match control {
            CallControl::Microphone => CallMute {
                microphone: !self.microphone,
                ..self
            },
            CallControl::Camera => CallMute {
                camera: !self.camera,
                ..self
            },
            CallControl::HangUp => self,
        }
    }

    pub fn wire(self) -> String {
        serde_json::json!({ "microphone": self.microphone, "camera": self.camera }).to_string()
    }
}

impl MediaCapture {
    pub fn calling(self) -> bool {
        self.camera || self.microphone
    }
}

impl NowPlaying {
    pub fn is_call(&self, capture: MediaCapture) -> bool {
        self.actions
            .iter()
            .any(|action| CALL_ACTIONS.contains(&action.as_str()))
            || (self.is_live() && capture.calling())
    }

    pub fn can_hang_up(&self) -> bool {
        self.actions.iter().any(|action| action == HANG_UP_ACTION)
    }
}

pub fn with_call(page: Option<NowPlaying>, since: Option<f64>) -> Option<NowPlaying> {
    let Some(since) = since else {
        return page;
    };
    match page {
        Some(now) if now.controllable && now.playback != Playback::None && !now.is_live() => {
            Some(now)
        }
        page => Some(NowPlaying {
            playback: Playback::Playing,
            position: 0.0,
            duration: None,
            rate: 1.0,
            timestamp: since,
            controllable: true,
            looping: false,
            ..page.unwrap_or_default()
        }),
    }
}

#[derive(Clone, Debug, Default)]
struct CallTab {
    capture: MediaCapture,
    mute: CallMute,
    frames: Vec<String>,
    since: f64,
    gap_from: Option<f64>,
}

#[derive(Clone, Debug, Default)]
pub struct CallBook {
    tabs: HashMap<TabId, CallTab>,
}

impl CallBook {
    pub fn mute(&self, tab: &TabId) -> CallMute {
        self.tabs.get(tab).map(|call| call.mute).unwrap_or_default()
    }

    pub fn capture(&self, tab: &TabId) -> MediaCapture {
        self.tabs
            .get(tab)
            .map(|call| call.capture)
            .unwrap_or_default()
    }

    pub fn note_capture(
        &mut self,
        tab: &TabId,
        capture: MediaCapture,
        now_ms: f64,
    ) -> Option<Vec<String>> {
        if !capture.calling() {
            if let Some(call) = self.tabs.get_mut(tab) {
                if call.capture.calling() {
                    call.gap_from = Some(now_ms);
                }
                call.capture = capture;
            }
            return None;
        }
        let call = self.tabs.entry(tab.clone()).or_default();
        call.capture = capture;
        let gap_from = call.gap_from.take()?;
        if now_ms - gap_from < CAPTURE_GAP_WINDOW_MS {
            return None;
        }
        call.since = 0.0;
        std::mem::take(&mut call.mute)
            .any()
            .then(|| call.frames.clone())
    }

    pub fn started(&mut self, tab: &TabId, now_ms: f64) -> Option<f64> {
        let call = self
            .tabs
            .get_mut(tab)
            .filter(|call| call.capture.calling())?;
        if call.since <= 0.0 {
            call.since = now_ms;
        }
        Some(call.since)
    }

    pub fn toggle(&mut self, tab: &TabId, control: CallControl) -> Option<(CallMute, Vec<String>)> {
        if control == CallControl::HangUp {
            return None;
        }
        let call = self.tabs.entry(tab.clone()).or_default();
        call.mute = call.mute.toggled(control);
        Some((call.mute, call.frames.clone()))
    }

    pub fn note_frame(&mut self, tab: &TabId, frame: &str) -> Option<CallMute> {
        if frame.is_empty() {
            return None;
        }
        let call = self.tabs.entry(tab.clone()).or_default();
        if !call.frames.iter().any(|known| known == frame) {
            if call.frames.len() >= MAX_CALL_FRAMES {
                call.frames.remove(0);
            }
            call.frames.push(frame.to_owned());
        }
        call.mute.any().then_some(call.mute)
    }

    pub fn forget(&mut self, tab: &TabId) -> bool {
        self.tabs.remove(tab).is_some_and(|call| call.mute.any())
    }

    pub fn retain(&mut self, keep: impl Fn(&TabId) -> bool) {
        self.tabs.retain(|tab, _| keep(tab));
    }
}

impl MediaBook {
    pub fn apply_call(
        &mut self,
        state: &BrowserState,
        tab: &TabId,
        page: Option<NowPlaying>,
        now_ms: f64,
    ) -> bool {
        let since = self.calls.started(tab, now_ms);
        self.apply(state, tab, with_call(page, since), now_ms)
    }

    pub fn shows_hover_player(&self, state: &BrowserState, tab: &TabId) -> bool {
        self.shows_mini_player(state, tab)
            || (pinned_with_media_controls(state, tab)
                && self.session(tab).is_some_and(|session| {
                    session.now.controllable
                        && session.played_at > 0.0
                        && session.now.is_call(self.calls.capture(tab))
                }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn mic() -> MediaCapture {
        MediaCapture {
            microphone: true,
            ..MediaCapture::default()
        }
    }

    fn song() -> NowPlaying {
        NowPlaying::sanitized(&json!({
            "title": "Song",
            "playbackState": "playing",
            "duration": 200.0,
            "actions": ["play", "pause"],
            "controllable": true,
        }))
        .unwrap()
    }

    #[test]
    fn a_tab_using_the_mic_with_nothing_playing_gets_a_live_call_session() {
        let call = with_call(None, Some(5_000.0)).expect("a call session");
        assert!(call.is_playing() && call.controllable && call.is_live());
        assert!(call.is_call(mic()));
        assert!(call.title.is_empty(), "the card shows the tab's own title");
        assert_eq!(with_call(None, None), None, "no capture, no session");
    }

    #[test]
    fn a_page_report_that_cant_be_controlled_keeps_its_name_and_hang_up_but_becomes_a_call() {
        let page = NowPlaying::sanitized(&json!({
            "title": "Standup",
            "playbackState": "none",
            "actions": ["hangup"],
            "controllable": false,
        }));
        let call = with_call(page, Some(5_000.0)).expect("a call session");
        assert_eq!(call.title, "Standup");
        assert!(call.can_hang_up() && call.controllable && call.is_playing());
    }

    #[test]
    fn a_call_card_counts_from_when_the_call_started_not_from_1970() {
        let tab = TabId::new("t");
        let mut book = CallBook::default();
        assert_eq!(book.started(&tab, 1_000.0), None, "no capture, no call");
        book.note_capture(&tab, mic(), 1_797_000_000_000.0);
        let since = book.started(&tab, 1_797_000_000_000.0);
        assert_eq!(book.started(&tab, 1_797_000_090_000.0), since);
        let call = with_call(None, since).expect("a call session");
        assert_eq!(call.position_at(1_797_000_065_000.0), 65.0);
        book.note_capture(&tab, MediaCapture::default(), 1_797_000_090_000.0);
        book.note_capture(&tab, mic(), 1_797_000_091_000.0);
        assert_eq!(
            book.started(&tab, 1_797_000_091_000.0),
            since,
            "a device switch's gap keeps the call's count"
        );
        book.note_capture(&tab, MediaCapture::default(), 1_797_000_092_000.0);
        book.note_capture(&tab, mic(), 1_797_000_100_000.0);
        assert_eq!(
            book.started(&tab, 1_797_000_100_000.0),
            Some(1_797_000_100_000.0),
            "a new call starts its own count"
        );
    }

    #[test]
    fn a_calls_own_live_audio_counts_from_the_call_not_from_when_it_was_attached() {
        let remote = NowPlaying::sanitized(&json!({
            "title": "Standup",
            "playbackState": "playing",
            "position": 3.0,
            "duration": null,
            "controllable": true,
            "timestamp": 35_000.0,
        }))
        .expect("a live report");
        let call = with_call(Some(remote), Some(5_000.0)).expect("a call session");
        assert_eq!(call.title, "Standup");
        assert_eq!(call.position_at(65_000.0), 60.0);
    }

    #[test]
    fn real_playback_passes_through_untouched() {
        assert_eq!(with_call(Some(song()), Some(5_000.0)), Some(song()));
        assert_eq!(with_call(Some(song()), None), Some(song()));
        assert!(
            !song().is_call(mic()),
            "a song with a duration keeps its controls"
        );
        assert!(!song().can_hang_up());
    }

    #[test]
    fn toggling_flips_one_device_and_hang_up_changes_no_mute() {
        let tab = TabId::new("t");
        let mut book = CallBook::default();
        assert_eq!(
            book.note_frame(&tab, "f1"),
            None,
            "nothing to send while unmuted"
        );
        let (mute, frames) = book.toggle(&tab, CallControl::Microphone).unwrap();
        assert_eq!(
            mute,
            CallMute {
                microphone: true,
                camera: false
            }
        );
        assert_eq!(frames, vec!["f1".to_owned()]);
        assert_eq!(book.toggle(&tab, CallControl::HangUp), None);
        let (mute, _) = book.toggle(&tab, CallControl::Camera).unwrap();
        assert!(mute.microphone && mute.camera);
        assert_eq!(
            book.note_frame(&tab, "f2"),
            Some(mute),
            "a new frame learns the mute"
        );
        assert_eq!(
            mute.wire(),
            json!({ "microphone": true, "camera": true }).to_string()
        );
        assert!(book.forget(&tab));
        assert_eq!(book.mute(&tab), CallMute::default());
    }

    #[test]
    fn a_mute_holds_through_a_device_switch_and_resets_when_a_later_call_starts() {
        let tab = TabId::new("t");
        let mut book = CallBook::default();
        assert_eq!(book.note_capture(&tab, mic(), 0.0), None);
        book.note_frame(&tab, "f1");
        book.toggle(&tab, CallControl::Microphone);
        book.note_capture(&tab, MediaCapture::default(), 10_000.0);
        assert!(book.mute(&tab).microphone, "the mute waits out the gap");
        assert!(!book.capture(&tab).calling());
        assert_eq!(
            book.note_capture(&tab, mic(), 10_000.0 + CAPTURE_GAP_WINDOW_MS - 1.0),
            None,
            "a mic the page reopens within the gap stays muted"
        );
        assert!(book.mute(&tab).microphone);
        let screen = MediaCapture {
            screen: true,
            ..MediaCapture::default()
        };
        book.note_capture(&tab, screen, 20_000.0);
        assert!(!book.capture(&tab).calling(), "sharing alone is no call");
        assert_eq!(
            book.note_capture(&tab, mic(), 20_000.0 + CAPTURE_GAP_WINDOW_MS),
            Some(vec!["f1".to_owned()]),
            "a later call starts live, and the frames that held the last one hear so"
        );
        assert_eq!(book.mute(&tab), CallMute::default());
        book.note_capture(&tab, MediaCapture::default(), 30_000.0);
        assert_eq!(
            book.note_capture(&tab, mic(), 40_000.0),
            None,
            "a call nothing muted needs no reset"
        );
    }

    #[test]
    fn a_tab_keeps_at_most_sixteen_call_frames() {
        let tab = TabId::new("t");
        let mut book = CallBook::default();
        assert_eq!(book.note_frame(&tab, ""), None);
        for n in 0..40 {
            book.note_frame(&tab, &format!("f{n}"));
            book.note_frame(&tab, &format!("f{n}"));
        }
        let (_, frames) = book.toggle(&tab, CallControl::Microphone).unwrap();
        assert_eq!(frames.len(), MAX_CALL_FRAMES);
        assert_eq!(frames.first().map(String::as_str), Some("f24"));
    }
}
