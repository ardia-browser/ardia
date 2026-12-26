use ardia_engine::{EngineEvent, PageMessage, TabAction, TabCommand};
use ardia_state::TabId;
use ardia_ui::UiHost;
use ardia_ui::host_data::HostTopics;
use ardia_ui::media::call::{CallControl, CallMute};
use ardia_ui::media::session::{MediaCommand, Session};

use crate::coordinator::AppCoordinator;

pub fn call_mute_commands(mute: CallMute, frames: &[String]) -> Vec<TabCommand> {
    let json = mute.wire();
    frames
        .iter()
        .map(|frame| TabCommand::CallFrame {
            frame: frame.clone(),
            kind: "call".into(),
            json: json.clone(),
        })
        .collect()
}

fn call_answer(mute: CallMute, asking: &PageMessage) -> TabCommand {
    let ask = asking
        .data()
        .as_ref()
        .and_then(|data| data.get("ask"))
        .and_then(serde_json::Value::as_u64);
    TabCommand::CallFrame {
        frame: asking.frame_id.clone(),
        kind: "call".into(),
        json: serde_json::json!({
            "microphone": mute.microphone,
            "camera": mute.camera,
            "ask": ask,
        })
        .to_string(),
    }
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
        let toggled = {
            let mut bridge = self.bridge.lock();
            let calls = &mut bridge.media.book.calls;
            calls.reachable(&tab).then(|| calls.toggle(&tab, control))
        };
        let Some((mute, frames)) = toggled.flatten() else {
            return;
        };
        self.send_to_call(&tab, call_mute_commands(mute, &frames));
        self.signal.emit(HostTopics::PAGE);
        self.wake_lifecycle();
    }

    pub(crate) fn note_call_frame(&self, tab: &TabId, message: &PageMessage) {
        let frame = message.frame_id.as_str();
        let checked = self
            .bridge
            .lock()
            .media
            .book
            .calls
            .frames_to_check(tab, frame);
        let mut alive = checked.clone();
        alive.retain(|listed| !self.call_frame_gone(tab, listed));
        let (mute, first) = {
            let mut bridge = self.bridge.lock();
            let calls = &mut bridge.media.book.calls;
            let reachable = calls.reachable(tab);
            calls.note_checked(tab, &checked, alive);
            let mute = calls.note_frame(tab, frame);
            (mute, !reachable && calls.reachable(tab))
        };
        if let Some(mute) = mute {
            self.send_to_call(tab, vec![call_answer(mute, message)]);
        }
        if first {
            self.signal.emit(HostTopics::PAGE);
        }
    }

    fn call_frame_gone(&self, tab: &TabId, frame: &str) -> bool {
        let (Some(engine_tab), Some(engine)) = (self.engine_tab(tab), self.engine()) else {
            return false;
        };
        let asked = TabAction::HasLiveFrame {
            frame: frame.to_owned(),
        };
        matches!(engine.tab_action(engine_tab, asked), Ok(false))
    }

    pub(crate) fn answer_unlisted_call_frame(&self, event: &EngineEvent) {
        let EngineEvent::PageMessage { tab, message } = event else {
            return;
        };
        if message.kind != "callTracks" {
            return;
        }
        let Some(engine) = self.engine() else {
            return;
        };
        if let Err(problem) = engine.tab_command(*tab, call_answer(CallMute::default(), message)) {
            log::debug!("a page outside the tab list didn't take its call answer: {problem}");
        }
    }

    pub(crate) fn media_session_of(&self, tab: &TabId) -> Option<Session> {
        let bridge = self.bridge.lock();
        let book = &bridge.media.book;
        book.call_session(tab, book.calls.reachable(tab))
    }

    pub(crate) fn publish_media_access(&self, tab: &TabId) {
        self.publish_tab_uses();
        self.signal.emit(HostTopics::PAGE);
        self.refresh_call_session(tab);
    }

    fn refresh_call_session(&self, tab: &TabId) {
        let capture = self.media_access(tab);
        let (reset, page) = {
            let mut bridge = self.bridge.lock();
            let media = &mut bridge.media;
            let reset = media.book.note_call_capture(tab, capture);
            let page = media.frames.get(tab).and_then(|f| f.selected().cloned());
            (reset, page)
        };
        self.set_now_playing(tab, page);
        if let Some(frames) = reset {
            self.send_to_call(tab, call_mute_commands(CallMute::default(), &frames));
            self.signal.emit(HostTopics::PAGE);
        }
    }

    fn send_to_call(&self, tab: &TabId, commands: Vec<TabCommand>) {
        let (Some(engine_tab), Some(engine)) = (self.engine_tab(tab), self.engine()) else {
            return;
        };
        for command in commands {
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
    use ardia_engine::{BrowserEngine, EngineTabId, MediaAccess, OpenTab};
    use ardia_ui::media::call::CAPTURE_GAP_WINDOW_MS;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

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

    fn mute(world: &World, tab: &TabId) -> Option<CallMute> {
        world
            .app
            .media_session_of(tab)
            .and_then(|session| session.call)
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
        world
            .app
            .run_call_control(tab.clone(), CallControl::Microphone);
        assert_eq!(
            mute(&world, tab),
            None,
            "no frame holds call tracks yet, so there is nothing Ardia can mute"
        );
        assert!(sent(&world, page, "call").is_empty());

        let redraws = Arc::new(AtomicUsize::new(0));
        let counted = Arc::clone(&redraws);
        let listening = world.app.signal.subscribe(HostTopics::PAGE, move |_| {
            counted.fetch_add(1, Ordering::Relaxed);
        });
        page_says(&world, page, "callTracks", r#"{"ask":1}"#, "top");
        assert_eq!(
            redraws.load(Ordering::Relaxed),
            1,
            "the card redraws once Ardia can mute the call"
        );
        page_says(&world, page, "callTracks", r#"{"ask":1}"#, "embed");
        assert_eq!(
            redraws.load(Ordering::Relaxed),
            1,
            "a further frame changes nothing on the card"
        );
        drop(listening);
        let live = serde_json::json!({ "microphone": false, "camera": false, "ask": 1 });
        assert_eq!(
            sent(&world, page, "call"),
            vec![("top".to_owned(), live.clone()), ("embed".to_owned(), live)],
            "each frame hears the tab's mute, even when nothing is muted, before its page gets the capture"
        );
        world
            .app
            .run_call_control(tab.clone(), CallControl::Microphone);
        let muted = serde_json::json!({ "microphone": true, "camera": false });
        assert_eq!(
            sent(&world, page, "call")[2..],
            [
                ("top".to_owned(), muted.clone()),
                ("embed".to_owned(), muted)
            ],
            "every frame holding call tracks goes quiet"
        );
        assert_eq!(mute(&world, tab).map(|mute| mute.microphone), Some(true));
        page_says(&world, page, "callTracks", r#"{"ask":3}"#, "late");
        assert_eq!(
            sent(&world, page, "call").last(),
            Some(&(
                "late".to_owned(),
                serde_json::json!({ "microphone": true, "camera": false, "ask": 3 })
            )),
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
        assert_eq!(mute(&world, tab), None, "no call, nothing to mute");
        capture(&world, page, true, false);
        assert_eq!(
            mute(&world, tab).map(|mute| mute.microphone),
            Some(true),
            "a device switch's gap keeps the mute"
        );
        assert_eq!(sent(&world, page, "call").len(), sent_before);

        capture(&world, page, false, false);
        ardia_ui::sidebar::motion_clock::advance(std::time::Duration::from_millis(
            CAPTURE_GAP_WINDOW_MS as u64,
        ));
        capture(&world, page, true, false);
        assert_eq!(
            mute(&world, tab),
            Some(CallMute::default()),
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
    fn a_new_call_frame_replaces_only_frames_that_are_gone() {
        let _scope = crate::control_scope::ControlScope::isolated();
        let world = World::new(1);
        let tab = &world.hidden[0];
        let page = world.engine_tab(tab);
        capture(&world, page, true, false);
        for n in 0..20 {
            page_says(&world, page, "callTracks", "{}", &format!("f{n}"));
        }
        world.engine.remove_frame("f3");
        for n in 20..26 {
            page_says(&world, page, "callTracks", "{}", &format!("f{n}"));
        }
        let before = sent(&world, page, "call").len();
        world
            .app
            .run_call_control(tab.clone(), CallControl::Microphone);
        let mut muted: Vec<String> = sent(&world, page, "call")
            .split_off(before)
            .into_iter()
            .map(|(frame, _)| frame)
            .collect();
        let mut alive: Vec<String> = (0..26)
            .filter(|n| *n != 3)
            .map(|n| format!("f{n}"))
            .collect();
        muted.sort();
        alive.sort();
        assert_eq!(
            muted, alive,
            "every frame that is still there is muted once"
        );
    }

    #[test]
    fn a_page_outside_the_tab_list_still_hears_an_answer() {
        let _scope = crate::control_scope::ControlScope::isolated();
        let world = World::new(1);
        let state = world.app.store().snapshot();
        let listed = state.tab(world.hidden[0].as_str()).expect("the tab");
        let page = world
            .engine
            .open_tab(
                world
                    .app
                    .engine_window(&listed.window_id)
                    .expect("an engine window"),
                OpenTab {
                    url: "https://unlisted.example/".into(),
                    profile: world
                        .app
                        .engine_profile(&listed.profile_id)
                        .expect("a profile"),
                    foreground: false,
                    container: None,
                },
            )
            .expect("a page");
        world.app.note_media_event(&EngineEvent::PageMessage {
            tab: page,
            message: PageMessage {
                kind: "callTracks".into(),
                json: r#"{"ask":5}"#.into(),
                frame_id: "top".into(),
                main_frame: true,
                origin: None,
            },
        });
        assert_eq!(
            sent(&world, page, "call"),
            vec![(
                "top".to_owned(),
                serde_json::json!({ "microphone": false, "camera": false, "ask": 5 })
            )],
            "its capture waits for one before it sends anything"
        );
    }

    #[test]
    fn a_mute_goes_to_every_frame_that_holds_call_tracks() {
        let mute = CallMute {
            microphone: true,
            camera: false,
        };
        let json = mute.wire();
        assert!(call_mute_commands(mute, &[]).is_empty());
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
