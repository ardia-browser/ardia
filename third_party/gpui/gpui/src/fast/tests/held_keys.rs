use crate::{
    AnyWindowHandle, AppContext as _, Context, FocusHandle, InputEvent as _,
    InteractiveElement as _, IntoElement, KeyDownEvent, KeyUpEvent, Keystroke, ParentElement as _,
    Render, TestAppContext, Window, dispatch_native_key, div, key_held_since_a_window_closed,
    note_keys_held_since_a_window_closed,
};

struct ClosesOnKey(FocusHandle);

impl Render for ClosesOnKey {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .track_focus(&self.0)
            .on_key_down(|_, window, _| window.remove_window())
            .child("window")
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Step {
    Press,
    Repeat,
    LetGo,
    CloseFront,
}

const STEPS: [Step; 4] = [Step::Press, Step::Repeat, Step::LetGo, Step::CloseFront];

fn can_happen(steps: &[Step], mut open: usize) -> bool {
    let mut down = false;
    steps.iter().all(|step| {
        let possible = open > 0 && (*step == Step::CloseFront || down != (*step == Step::Press));
        match step {
            Step::Press => down = true,
            Step::LetGo => down = false,
            Step::CloseFront => open = open.saturating_sub(1),
            Step::Repeat => {}
        }
        possible
    })
}

struct X11<'a> {
    cx: &'a mut TestAppContext,
    windows: Vec<(AnyWindowHandle, bool)>,
    down_since: Option<AnyWindowHandle>,
    chromium_saw_press: bool,
    another_key_is_down: bool,
}

impl X11<'_> {
    fn note_held(&self, window_closed: bool) {
        let w = self.down_since.is_some() && window_closed;
        let held = [(w, "w"), (self.another_key_is_down, "x")];
        note_keys_held_since_a_window_closed(
            held.iter()
                .filter(|(down, _)| *down)
                .map(|(_, name)| (*name).to_owned())
                .collect(),
        );
    }

    fn key_reaches_front(&mut self, repeat: bool) -> bool {
        let (front, page) = self.windows[0];
        if page {
            let marked = std::mem::replace(&mut self.chromium_saw_press, true);
            return !self.cx.update(|cx| {
                let names = ["w".to_owned()];
                let held = key_held_since_a_window_closed(&names);
                cx.page_key_outlived_its_window(front.window_id(), &names, marked, held)
            });
        }
        let press = KeyDownEvent {
            keystroke: Keystroke::parse("ctrl-shift-w").unwrap(),
            is_held: false,
            prefer_character_input: false,
        };
        dispatch_native_key(repeat, Vec::new(), || {
            self.cx.update_window(front, |_, window, cx| {
                window.dispatch_event(press.to_platform_input(), cx);
                std::mem::take(&mut window.removed)
            })
        })
        .unwrap()
    }

    fn step(&mut self, step: Step) {
        let (front, page) = self.windows[0];
        match step {
            Step::Press => {
                self.down_since = Some(front);
                assert!(self.key_reaches_front(false), "a new press always runs");
            }
            Step::Repeat => {
                let origin = self.down_since;
                let open = self.windows.iter().any(|(open, _)| Some(*open) == origin);
                assert_eq!(self.key_reaches_front(true), open);
            }
            Step::LetGo => {
                self.down_since = None;
                if !page {
                    let release = KeyUpEvent {
                        keystroke: Keystroke::parse("ctrl-shift-w").unwrap(),
                    };
                    self.cx
                        .update_window(front, |_, window, cx| {
                            window.dispatch_event(release.to_platform_input(), cx);
                        })
                        .unwrap();
                }
                self.note_held(false);
                self.chromium_saw_press &= !page;
            }
            Step::CloseFront => {
                self.cx
                    .update_window(front, |_, window, _| window.remove_window())
                    .unwrap();
                self.windows.remove(0);
                self.note_held(true);
            }
        }
    }
}

#[crate::test]
fn only_repeats_of_a_key_whose_window_closed_are_dropped(cx: &mut TestAppContext) {
    const LENGTH: u32 = 6;
    for (pages, another_key_is_down) in (0..8u32).flat_map(|p| [(p, false), (p, true)]) {
        for plan in 0..4usize.pow(LENGTH) {
            let steps: Vec<Step> = (0..LENGTH)
                .map(|at| STEPS[plan / 4usize.pow(at) % 4])
                .collect();
            if !can_happen(&steps, 3) {
                continue;
            }
            let windows = (0..3)
                .map(|at| {
                    let window = cx.add_window(|_, cx| ClosesOnKey(cx.focus_handle()));
                    window
                        .update(cx, |view, window, cx| window.focus(&view.0, cx))
                        .unwrap();
                    (window.into(), (pages >> at) & 1 == 1)
                })
                .collect();
            note_keys_held_since_a_window_closed(Vec::new());
            let mut x11 = X11 {
                cx: &mut *cx,
                windows,
                down_since: None,
                chromium_saw_press: false,
                another_key_is_down,
            };
            for step in &steps {
                x11.step(*step);
            }
            for (window, _) in std::mem::take(&mut x11.windows) {
                cx.update_window(window, |_, window, _| window.remove_window())
                    .unwrap();
            }
        }
    }
}

#[crate::test]
fn holding_a_key_that_closes_its_window_closes_only_that_one(cx: &mut TestAppContext) {
    let windows: Vec<AnyWindowHandle> = (0..4)
        .map(|_| {
            let window = cx.add_window(|_, cx| ClosesOnKey(cx.focus_handle()));
            window
                .update(cx, |view, window, cx| window.focus(&view.0, cx))
                .unwrap();
            window.into()
        })
        .collect();
    let key = |cx: &mut TestAppContext, is_held| {
        let front = *cx.windows().first().unwrap();
        cx.update_window(front, |_, window, cx| {
            window.dispatch_event(
                KeyDownEvent {
                    keystroke: Keystroke::parse("ctrl-shift-w").unwrap(),
                    is_held,
                    prefer_character_input: false,
                }
                .to_platform_input(),
                cx,
            )
        })
        .unwrap()
    };
    key(cx, false);
    assert_eq!(cx.windows().len(), windows.len() - 1);
    for _ in 0..20 {
        assert!(!key(cx, true).propagate, "Windows would act on it itself");
    }
    assert_eq!(cx.windows().len(), windows.len() - 1);
    key(cx, false);
    assert_eq!(cx.windows().len(), windows.len() - 2, "a new press runs");
}

#[crate::test]
fn a_repeat_marks_only_its_own_event(cx: &mut TestAppContext) {
    let [first, second, third] = [(); 3].map(|()| {
        let window = cx.add_window(|_, cx| ClosesOnKey(cx.focus_handle()));
        window
            .update(cx, |view, window, cx| window.focus(&view.0, cx))
            .unwrap();
        AnyWindowHandle::from(window)
    });
    let shortcut = || Keystroke::parse("ctrl-shift-w").unwrap();
    let native = |cx: &mut TestAppContext, window: AnyWindowHandle, repeat| {
        let press = KeyDownEvent {
            keystroke: shortcut(),
            is_held: false,
            prefer_character_input: false,
        };
        dispatch_native_key(repeat, Vec::new(), || {
            cx.update_window(window, |_, window, cx| {
                window.dispatch_event(press.to_platform_input(), cx);
            })
        })
        .unwrap();
    };
    let sent = |cx: &mut TestAppContext, window: AnyWindowHandle| {
        cx.update_window(window, |_, window, cx| {
            window.dispatch_keystroke(shortcut(), cx);
        })
        .unwrap();
    };
    native(cx, first, false);
    native(cx, second, true);
    assert_eq!(cx.windows().len(), 2, "the repeat is dropped");
    sent(cx, second);
    assert_eq!(cx.windows(), [third], "a shortcut sent after it runs");
    dispatch_native_key(true, Vec::new(), || {
        cx.update_window(third, |_, window, cx| {
            let repeat = KeyDownEvent {
                keystroke: shortcut(),
                is_held: false,
                prefer_character_input: false,
            };
            window.dispatch_event(repeat.to_platform_input(), cx);
            assert!(!window.removed);
        })
        .unwrap();
        sent(cx, third);
    });
    assert!(cx.windows().is_empty(), "one sent during it runs too");
}

#[crate::test]
fn letting_go_of_shift_makes_no_new_key_of_a_held_one(cx: &mut TestAppContext) {
    let [first, second] = [(); 2].map(|()| {
        let window = cx.add_window(|_, cx| ClosesOnKey(cx.focus_handle()));
        window
            .update(cx, |view, window, cx| window.focus(&view.0, cx))
            .unwrap();
        AnyWindowHandle::from(window)
    });
    let slash = |cx: &mut TestAppContext, window: AnyWindowHandle, name: &str, repeat| {
        let press = KeyDownEvent {
            keystroke: Keystroke {
                key: name.to_owned(),
                ..Keystroke::parse("ctrl-a").unwrap()
            },
            is_held: false,
            prefer_character_input: false,
        };
        let names = vec!["/".to_owned(), "?".to_owned()];
        dispatch_native_key(repeat, names, || {
            cx.update_window(window, |_, window, cx| {
                window.dispatch_event(press.to_platform_input(), cx);
            })
        })
        .unwrap();
    };
    slash(cx, first, "?", false);
    slash(cx, second, "?", true);
    slash(cx, second, "/", true);
    assert_eq!(cx.windows(), [second]);
    slash(cx, second, "/", false);
    assert!(cx.windows().is_empty(), "a new press runs");
}

#[crate::test]
fn another_key_pressed_meanwhile_frees_no_held_key(cx: &mut TestAppContext) {
    let [first, second, third] = [(); 3].map(|()| {
        let window = cx.add_window(|_, cx| ClosesOnKey(cx.focus_handle()));
        window
            .update(cx, |view, window, cx| window.focus(&view.0, cx))
            .unwrap();
        AnyWindowHandle::from(window)
    });
    let press = |cx: &mut TestAppContext, window: AnyWindowHandle, key: &'static str, is_held| {
        cx.update_window(window, |_, window, cx| {
            window.dispatch_event(
                KeyDownEvent {
                    keystroke: Keystroke::parse(key).unwrap(),
                    is_held,
                    prefer_character_input: false,
                }
                .to_platform_input(),
                cx,
            );
        })
        .unwrap();
    };
    press(cx, first, "ctrl-shift-w", false);
    press(cx, third, "ctrl-t", false);
    press(cx, second, "ctrl-shift-w", true);
    press(cx, second, "ctrl-t", true);
    assert_eq!(cx.windows(), [second]);
    let page_drops = |cx: &mut TestAppContext, name: &str, held| {
        cx.update(|cx| {
            cx.page_key_outlived_its_window(second.window_id(), &[name.to_owned()], false, held)
        })
    };
    assert!(page_drops(cx, "w", true) && page_drops(cx, "t", true));
    assert!(!page_drops(cx, "w", false), "a new press");
    assert!(page_drops(cx, "t", true), "says nothing about another key");
}

#[crate::test]
fn a_key_let_go_before_its_window_closed_drops_nothing_later(cx: &mut TestAppContext) {
    for lets_go_first in [true, false] {
        let [first, second] = [(); 2].map(|()| {
            let window = cx.add_window(|_, cx| ClosesOnKey(cx.focus_handle()));
            window
                .update(cx, |view, window, cx| window.focus(&view.0, cx))
                .unwrap();
            AnyWindowHandle::from(window)
        });
        let keystroke = || Keystroke::parse("ctrl-shift-w").unwrap();
        let send = |cx: &mut TestAppContext, window: AnyWindowHandle, down: Option<bool>| {
            let event = match down {
                Some(is_held) => KeyDownEvent {
                    keystroke: keystroke(),
                    is_held,
                    prefer_character_input: false,
                }
                .to_platform_input(),
                None => KeyUpEvent {
                    keystroke: keystroke(),
                }
                .to_platform_input(),
            };
            cx.update_window(window, |_, window, cx| {
                window.dispatch_event(event, cx);
                std::mem::take(&mut window.removed)
            })
            .unwrap()
        };
        assert!(send(cx, first, Some(false)));
        if lets_go_first {
            send(cx, first, None);
        }
        cx.update_window(first, |_, window, _| window.remove_window())
            .unwrap();
        if !lets_go_first {
            send(cx, second, None);
        }
        assert_eq!(send(cx, second, Some(true)), lets_go_first);
        cx.update_window(second, |_, window, _| window.remove_window())
            .unwrap();
    }
}
