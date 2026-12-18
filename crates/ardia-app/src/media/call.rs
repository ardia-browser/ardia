use ardia_engine::TabCommand;
use ardia_state::TabId;
use ardia_ui::UiHost;
use ardia_ui::host_data::HostTopics;
use ardia_ui::media::call::{CallControl, CallMute};
use ardia_ui::media::session::MediaCommand;

use crate::coordinator::AppCoordinator;

pub fn call_mute_commands(mute: CallMute, frames: &[String]) -> Vec<TabCommand> {
    let json = mute.wire();
    if frames.is_empty() {
        return vec![TabCommand::CallPage {
            kind: "call".into(),
            json,
        }];
    }
    frames
        .iter()
        .map(|frame| TabCommand::CallFrame {
            frame: frame.clone(),
            kind: "call".into(),
            json: json.clone(),
        })
        .collect()
}

impl AppCoordinator {
    pub(crate) fn run_call_control(&self, tab: TabId, control: CallControl) {
        if control == CallControl::HangUp {
            self.send_media_command(&tab, MediaCommand::HangUp);
            return;
        }
        if !self.media_access(&tab).calling() {
            return;
        }
        let toggled = self.bridge.lock().media.book.calls.toggle(&tab, control);
        let Some((mute, frames)) = toggled else {
            return;
        };
        self.send_call_mute(&tab, mute, &frames);
        self.signal.emit(HostTopics::PAGE);
        self.wake_lifecycle();
    }

    pub(crate) fn note_call_frame(&self, tab: &TabId, frame: &str) {
        let mute = self.bridge.lock().media.book.calls.note_frame(tab, frame);
        if let Some(mute) = mute {
            self.send_call_mute(tab, mute, &[frame.to_owned()]);
        }
    }

    pub(crate) fn call_mute_of(&self, tab: &TabId) -> CallMute {
        self.bridge.lock().media.book.calls.mute(tab)
    }

    pub(crate) fn refresh_call_session(&self, tab: &TabId) {
        let capture = self.media_access(tab);
        let (reset, page) = {
            let mut bridge = self.bridge.lock();
            let media = &mut bridge.media;
            let reset =
                media
                    .book
                    .calls
                    .note_capture(tab, capture, ardia_ui::media::mini_player::now_ms());
            let page = media.frames.get(tab).and_then(|f| f.selected().cloned());
            (reset, page)
        };
        self.set_now_playing(tab, page);
        if let Some(frames) = reset {
            self.send_call_mute(tab, CallMute::default(), &frames);
            self.signal.emit(HostTopics::PAGE);
        }
    }

    fn send_call_mute(&self, tab: &TabId, mute: CallMute, frames: &[String]) {
        let (Some(engine_tab), Some(engine)) = (self.engine_tab(tab), self.engine()) else {
            return;
        };
        for command in call_mute_commands(mute, frames) {
            if let Err(problem) = engine.tab_command(engine_tab, command) {
                log::debug!("{tab} didn't take the call mute: {problem}");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tab_lifecycle::tests::World;
    use ardia_engine::{EngineEvent, EngineTabId, MediaAccess, PageMessage};
    use ardia_ui::media::call::CAPTURE_GAP_WINDOW_MS;

    fn capture(world: &World, tab: EngineTabId, microphone: bool, camera: bool) {
        world.engine.emit(EngineEvent::MediaAccessChanged {
            tab,
            access: MediaAccess {
                camera,
                microphone,
                screen: false,
            },
        });
        world.pump();
    }

    fn page_says(world: &World, tab: EngineTabId, kind: &str, json: &str, frame: &str) {
        world.engine.emit(EngineEvent::PageMessage {
            tab,
            message: PageMessage {
                kind: kind.into(),
                json: json.into(),
                frame_id: frame.into(),
                main_frame: frame == "top",
                origin: None,
            },
        });
        world.pump();
    }

    fn sent(world: &World, tab: EngineTabId, kind: &str) -> Vec<(String, serde_json::Value)> {
        world
            .engine
            .page_calls(tab)
            .into_iter()
            .filter(|(sent, _, _)| sent == kind)
            .map(|(_, frame, json)| (frame, serde_json::from_str(&json).expect("json")))
            .collect()
    }

    #[test]
    fn a_tab_that_only_uses_the_mic_gets_a_call_card_until_the_call_ends() {
        let _scope = crate::control_scope::ControlScope::isolated();
        let world = World::new(1);
        let tab = &world.hidden[0];
        let page = world.engine_tab(tab);
        assert!(world.app.media_session_of(tab).is_none());
        capture(&world, page, true, false);
        let session = world.app.media_session_of(tab).expect("a call card");
        assert!(session.now.is_call(world.app.media_access(tab)));
        assert!(world.app.media_access(tab).calling());

        page_says(&world, page, "callTracks", "{}", "top");
        page_says(&world, page, "callTracks", "{}", "embed");
        assert!(
            sent(&world, page, "call").is_empty(),
            "nothing to send while unmuted"
        );
        world
            .app
            .run_call_control(tab.clone(), CallControl::Microphone);
        let muted = serde_json::json!({ "microphone": true, "camera": false });
        assert_eq!(
            sent(&world, page, "call"),
            vec![
                ("top".to_owned(), muted.clone()),
                ("embed".to_owned(), muted.clone())
            ],
            "every frame holding call tracks goes quiet"
        );
        assert!(world.app.call_mute(tab).microphone);
        page_says(&world, page, "callTracks", "{}", "late");
        assert_eq!(
            sent(&world, page, "call").last(),
            Some(&("late".to_owned(), muted)),
            "a frame that joins later learns the mute"
        );

        world.app.run_call_control(tab.clone(), CallControl::HangUp);
        assert_eq!(
            sent(&world, page, "media")
                .last()
                .map(|(_, json)| json["action"].clone()),
            Some(serde_json::json!("hangup"))
        );

        ardia_ui::sidebar::motion_clock::step_by_hand();
        let sent_before = sent(&world, page, "call").len();
        capture(&world, page, false, false);
        assert!(
            world.app.media_session_of(tab).is_none(),
            "the card goes with the call"
        );
        world.app.run_call_control(tab.clone(), CallControl::Camera);
        assert!(!world.app.call_mute(tab).camera, "no call, nothing to mute");
        capture(&world, page, true, false);
        assert!(
            world.app.call_mute(tab).microphone,
            "a device switch's gap keeps the mute"
        );
        assert_eq!(sent(&world, page, "call").len(), sent_before);

        capture(&world, page, false, false);
        ardia_ui::sidebar::motion_clock::advance(std::time::Duration::from_millis(
            CAPTURE_GAP_WINDOW_MS as u64,
        ));
        capture(&world, page, true, false);
        assert_eq!(
            world.app.call_mute(tab),
            CallMute::default(),
            "a later call starts live"
        );
        let unmuted = serde_json::json!({ "microphone": false, "camera": false });
        assert_eq!(
            sent(&world, page, "call")[sent_before..],
            [
                ("top".to_owned(), unmuted.clone()),
                ("embed".to_owned(), unmuted.clone()),
                ("late".to_owned(), unmuted)
            ],
            "every frame that held the last call's tracks lets go of its mute"
        );
        ardia_ui::sidebar::motion_clock::run_freely();
    }

    #[test]
    fn a_mute_goes_to_every_frame_that_holds_call_tracks_or_else_the_page() {
        let mute = CallMute {
            microphone: true,
            camera: false,
        };
        let json = mute.wire();
        assert_eq!(
            call_mute_commands(mute, &[]),
            vec![TabCommand::CallPage {
                kind: "call".into(),
                json: json.clone(),
            }]
        );
        assert_eq!(
            call_mute_commands(mute, &["top".into(), "embed".into()]),
            vec![
                TabCommand::CallFrame {
                    frame: "top".into(),
                    kind: "call".into(),
                    json: json.clone(),
                },
                TabCommand::CallFrame {
                    frame: "embed".into(),
                    kind: "call".into(),
                    json,
                },
            ]
        );
    }
}
