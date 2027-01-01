use gpui::accesskit::{Action as A11yAction, ActionData, Role};
use gpui::{Modifiers, TestAppContext, VisualTestContext, WindowHandle};

use super::a11y_scenes_browser::press;
use super::a11y_scenes_onboarding::{onboarding_window, show_question, spoken_on};
use super::slider_set_value::{ask, spoken};
use super::support::{FRAME, OpenWindow as _, SteppedClock};
use super::us_english_copy::{is_copy, sources, string_literals};
use crate::UiHost as _;
use crate::onboarding::OnboardingWindowView;
use crate::onboarding::flow::{QuestionId, patch};
use crate::platform::Platform;

const MAC_WORDS: [&str; 6] = ["Mac", "Macs", "Dock", "Option", "Return", "menu bar"];

const MAC_ONLY_COPY: [(&str, &str); 2] = [
    (
        "tour.rs",
        "Everything else is in the menu bar and in Settings (⌘,). You can take this tour again from the Help menu.",
    ),
    ("screens.rs", "Add Ardia to Dock"),
];

fn mac_words_in(text: &str) -> Vec<&'static str> {
    let words = text
        .split(|c: char| !c.is_alphanumeric())
        .collect::<Vec<_>>()
        .join(" ");
    let mut found: Vec<&str> = MAC_WORDS
        .into_iter()
        .filter(|word| format!(" {words} ").contains(&format!(" {word} ")))
        .collect();
    found.extend(crate::platform_copy::mac_only_words_in(text));
    found
}

#[test]
fn welcome_and_the_tour_name_mac_things_only_where_a_mac_shows_them() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/onboarding");
    let mut files = Vec::new();
    sources(&root, &mut files);
    let mut found = Vec::new();
    for file in &files {
        let name = file
            .strip_prefix(&root)
            .expect("under onboarding")
            .to_string_lossy()
            .replace('\\', "/");
        if name.starts_with("preview/desktop") {
            continue;
        }
        let source = std::fs::read_to_string(file).expect("a source file reads");
        for (_, text) in string_literals(&source) {
            if is_copy(&text)
                && !MAC_ONLY_COPY.contains(&(name.as_str(), text.as_str()))
                && !mac_words_in(&text).is_empty()
            {
                found.push(format!("{name}: {text}"));
            }
        }
    }
    assert!(files.len() > 15, "only {} source files", files.len());
    assert!(
        found.is_empty(),
        "Windows and Linux show this too, so word it per platform in platform_copy.rs:\n{}",
        found.join("\n")
    );
    for (text, words) in [
        ("Auto · Dark like your Mac", vec!["Mac"]),
        ("In your Dock", vec!["Dock"]),
        ("It is in the menu bar.", vec!["menu bar"]),
        ("Press Return", vec!["Return"]),
        ("Machine options, docked", vec![]),
    ] {
        assert_eq!(mac_words_in(text), words, "{text}");
    }
}

#[test]
fn the_tour_shows_no_mac_words_or_signs_on_windows_and_linux() {
    for platform in [Platform::Windows, Platform::Linux] {
        for stop in crate::onboarding::tour::stops(Some("Ctrl+S"), platform) {
            assert!(mac_words_in(&stop.body).is_empty(), "{}", stop.body);
            assert!(!stop.body.contains(['⌘', '⌃', '⌥', '⇧']), "{}", stop.body);
        }
    }
}

#[gpui::test]
fn a_preset_picked_first_leaves_your_own_search_engine_on_offer(cx: &mut TestAppContext) {
    let _clock = SteppedClock::start();
    let (host, first) = onboarding_window(cx);
    first.with_view(cx, |_, window, _| window.remove_window());
    use_own_engine(&host);
    cx.run_until_parked();
    let shared: std::sync::Arc<dyn crate::UiHost> = host.clone();
    let handle = cx
        .update(|cx| crate::open_onboarding_picker(shared, false, cx))
        .expect("setup opens again")
        .downcast::<crate::onboarding::OnboardingWindowView>()
        .expect("an onboarding window");
    cx.run_until_parked();
    handle.with_view(cx, |view, window, cx| {
        view.flow.mode = crate::onboarding::flow::SetupMode::Custom;
        view.flow
            .choose_source(Some(crate::onboarding::flow::Source::Chrome));
        view.forward(window, cx);
    });
    let engine = || host.store().snapshot().settings.search_engine.clone();
    assert_eq!(engine(), "google", "the preset is in");
    for _ in 0..30 {
        cx.run_until_parked();
        if handle.read_view(cx, |view, _| view.current()) == Some(QuestionId::Engine) {
            break;
        }
        handle.with_view(cx, |view, window, cx| view.forward(window, cx));
    }
    for _ in 0..120 {
        crate::sidebar::motion_clock::advance(FRAME);
        handle.with_view(cx, |_, window, _| window.refresh());
        cx.run_until_parked();
    }
    assert!(press(cx, handle.into(), Role::RadioButton, "Docs"));
    handle.with_view(cx, |view, window, cx| view.forward(window, cx));
    assert_eq!(engine(), "docs");
}

#[cfg(not(target_os = "macos"))]
#[gpui::test]
fn no_welcome_question_shows_mac_words_or_signs_off_the_mac(cx: &mut TestAppContext) {
    let (_, handle) = onboarding_window(cx);
    let questions = handle.with_view(cx, |view, _, _| {
        view.flow.mode = crate::onboarding::flow::SetupMode::Custom;
        view.flow.sections(&view.context())
    });
    assert!(questions.len() > 10);
    for (_, _, question) in questions {
        for node in spoken_on(cx, handle, question) {
            let label = node.label;
            assert!(
                mac_words_in(&label).is_empty() && !label.contains(['⌘', '⌃', '⌥', '⇧']),
                "{question:?}: {label}"
            );
        }
    }
}

#[gpui::test]
fn the_last_welcome_step_names_the_tabs_when_they_sit_on_top(cx: &mut TestAppContext) {
    use state::model::TabLayout;

    let (host, handle) = onboarding_window(cx);
    let window = host.store().snapshot().main_window_for(None).cloned();
    for (layout, answer, label) in [
        (TabLayout::Sidebar, "top", "Hide the sidebar for more room"),
        (TabLayout::Top, "sidebar", "Hide the tabs for more room"),
    ] {
        handle.with_view(cx, |view, _, cx| {
            let answer = serde_json::json!(answer);
            view.change(patch(&[("tabLayout", answer)]), false, cx);
        });
        host.dispatch(state::Action::SetTabLayout {
            window: window.clone(),
            layout,
        });
        cx.run_until_parked();
        let shown = handle.read_view(cx, |view, _| view.outro_shortcuts());
        assert_eq!(shown.len(), 3, "{layout:?}");
        assert_eq!(shown[2].1, label, "the window's layout, not the answer");
    }
}

#[gpui::test]
fn your_own_search_engine_can_be_picked_again_in_welcome(cx: &mut TestAppContext) {
    let (host, handle) = onboarding_window(cx);
    use_own_engine(&host);
    cx.run_until_parked();
    show_question(cx, handle, QuestionId::Engine);
    for (tile, chosen) in [("DuckDuckGo", "duckduckgo"), ("Docs", "docs")] {
        assert!(press(cx, handle.into(), Role::RadioButton, tile), "{tile}");
        let picked = handle.with_view(cx, |view, _, _| {
            view.flow.resolve_str("searchEngine", &view.context())
        });
        assert_eq!(picked, chosen);
    }
}

#[gpui::test]
fn a_search_engine_removed_after_it_was_picked_is_never_saved(cx: &mut TestAppContext) {
    let _clock = SteppedClock::start();
    let set = |key: &str, value: serde_json::Value| state::Action::UpdateSettings {
        patch: state::settings::SettingsPatch::new().set(key, value),
        from_sync: false,
    };
    for way in ["button", "down", "dot", "wheel", "code", "at once"] {
        let (host, handle) = onboarding_window(cx);
        use_own_engine(&host);
        cx.run_until_parked();
        host.dispatch(set("searchEngine", "duckduckgo".into()));
        cx.run_until_parked();
        show_question(cx, handle, QuestionId::Engine);
        for _ in 0..120 {
            crate::sidebar::motion_clock::advance(FRAME);
            handle.with_view(cx, |_, window, _| window.refresh());
            cx.run_until_parked();
        }
        assert!(press(cx, handle.into(), Role::RadioButton, "Docs"), "{way}");
        host.dispatch(set("customSearchEngines", serde_json::json!([])));
        if way != "at once" {
            cx.run_until_parked();
            let shown = handle.read_view(cx, |view, _| {
                view.flow.resolve_str("searchEngine", &view.context())
            });
            assert_eq!(shown, "duckduckgo", "{way}");
        }
        let mut visual = gpui::VisualTestContext::from_window(handle.into(), cx);
        match way {
            "button" => assert!(press(cx, handle.into(), Role::Button, "Continue")),
            "down" => visual.simulate_keystrokes(way),
            "dot" => handle.with_view(cx, |view, window, cx| {
                let next = view.flow.section_index(&view.context()) + 1;
                view.go_to_section(next, window, cx);
            }),
            "wheel" => {
                let at = visual.debug_bounds("onboarding-active").expect("a section");
                visual.simulate_event(gpui::ScrollEvent {
                    position: at.center(),
                    delta: gpui::ScrollDelta::Lines(gpui::point(0.0, -3.0)),
                    ..Default::default()
                });
            }
            "code" => {
                let choices = crate::onboarding::setup_code::SetupChoices {
                    settings: patch(&[("tabLayout", "top".into())]),
                    ..Default::default()
                };
                show_question(cx, handle, QuestionId::Source);
                handle.with_view(cx, |view, window, cx| view.open_setup_code(window, cx));
                cx.run_until_parked();
                visual.simulate_input(&crate::onboarding::setup_code::encode(&choices));
                visual.simulate_keystrokes("enter");
                let layout = host.store().snapshot().settings.tab_layout;
                assert_eq!(layout, state::model::TabLayout::Top, "code applied");
                show_question(cx, handle, QuestionId::Engine);
                handle.with_view(cx, |view, window, cx| view.forward(window, cx));
            }
            _ => handle.with_view(cx, |view, window, cx| view.forward(window, cx)),
        }
        cx.run_until_parked();
        let current = handle.read_view(cx, |view, _| view.current());
        assert_ne!(current, Some(QuestionId::Engine), "{way} moves on");
        let saved = host.store().snapshot().settings.search_engine.clone();
        assert_eq!(saved, "duckduckgo", "{way}");
        handle.with_view(cx, |_, window, _| window.remove_window());
        cx.run_until_parked();
    }
}

#[gpui::test]
fn an_engine_picked_before_an_extension_took_over_search_is_never_saved(cx: &mut TestAppContext) {
    let set = |key: &str, value: serde_json::Value| state::Action::UpdateSettings {
        patch: state::settings::SettingsPatch::new().set(key, value),
        from_sync: false,
    };
    let (host, handle) = onboarding_window(cx);
    use_own_engine(&host);
    cx.run_until_parked();
    show_question(cx, handle, QuestionId::Engine);
    assert!(press(cx, handle.into(), Role::RadioButton, "Docs"));
    host.dispatch(set("searchEngine", "duckduckgo".into()));
    let profile = host.store().snapshot().last_active_profile();
    let finder = serde_json::json!([{
        "profile": profile.as_str(), "extensionId": "aaa", "extensionName": "Finder",
        "name": "Finder", "keyword": "find", "url": "https://find.example/?q=%s",
        "isDefault": true,
    }]);
    host.dispatch(set("extensionSearchEngines", finder));
    cx.run_until_parked();
    let shown = handle.read_view(cx, |view, _| view.chosen_engine(&view.context()).name);
    assert_eq!(shown, "Finder");

    assert!(press(cx, handle.into(), Role::Button, "Continue"));
    cx.run_until_parked();
    let current = handle.read_view(cx, |view, _| view.current());
    assert_ne!(current, Some(QuestionId::Engine));
    let saved = host.store().snapshot().settings.search_engine.clone();
    assert_eq!(saved, "duckduckgo");
}

pub(super) fn use_own_engine(host: &crate::mock::MockUiHost) {
    host.dispatch(state::Action::UpdateSettings {
        patch: state::settings::SettingsPatch::new()
            .set(
                "customSearchEngines",
                serde_json::json!([{
                    "id": "docs", "name": "Docs", "keyword": "docs",
                    "url": "https://docs.example/?q=%s"
                }]),
            )
            .set("searchEngine", "docs"),
        from_sync: false,
    });
}

#[cfg(not(target_os = "macos"))]
#[gpui::test]
fn onboarding_names_desktop_keys_off_the_mac(cx: &mut TestAppContext) {
    let (_, handle) = onboarding_window(cx);
    let labels: Vec<String> = spoken_on(cx, handle, QuestionId::TabsMore)
        .into_iter()
        .map(|node| node.label)
        .collect();
    for expected in [
        "Ctrl+Z reopens closed tabs",
        "Ctrl-click on a link makes a tab group",
        "Shift-click",
        "Alt-click",
    ] {
        assert!(
            labels.iter().any(|label| label == expected),
            "{expected} in {labels:?}"
        );
    }
    for label in &labels {
        assert!(!label.contains(['⌘', '⌃', '⌥', '⇧']), "{label}");
    }
    for (mac, desktop) in [
        ("Where does ⌘L open?", "Where does Ctrl+L open?"),
        ("What does ⌘T open?", "What does Ctrl+T open?"),
        ("What ⌘T and ⌘L open", "What Ctrl+T and Ctrl+L open"),
        ("⌘L opens in the center", "Ctrl+L opens in the center"),
        ("⌘T opens the New Tab page", "Ctrl+T opens the New Tab page"),
        ("⌘Q", "Ctrl+Shift+Q"),
        ("⌃Tab", "Ctrl+Tab"),
    ] {
        assert_eq!(crate::settings::rows::shown_keys(mac).as_ref(), desktop);
    }
}

#[cfg(target_os = "macos")]
#[gpui::test]
fn onboarding_keeps_mac_glyphs_on_the_mac(cx: &mut TestAppContext) {
    let (_, handle) = onboarding_window(cx);
    let labels: Vec<String> = spoken_on(cx, handle, QuestionId::TabsMore)
        .into_iter()
        .map(|node| node.label)
        .collect();
    assert!(
        labels.iter().any(|label| label == "⌘Z reopens closed tabs"),
        "{labels:?}"
    );
}

struct SetupSlider {
    question: QuestionId,
    selector: &'static str,
    label: &'static str,
    unit: &'static str,
    setting: fn(&state::settings::Settings) -> f64,
}

const THICKNESS: SetupSlider = SetupSlider {
    question: QuestionId::Frame,
    selector: "onboarding-frame-thickness",
    label: "Thickness",
    unit: " pt",
    setting: |settings| settings.page_frame,
};

const TINT: SetupSlider = SetupSlider {
    question: QuestionId::Style,
    selector: "onboarding-tint-amount",
    label: "Tint amount",
    unit: "%",
    setting: |settings| (settings.glass_tint_amount * 100.0).round(),
};

struct SliderShown {
    host: std::sync::Arc<crate::mock::MockUiHost>,
    handle: WindowHandle<OnboardingWindowView>,
    visual: VisualTestContext,
}

impl SliderShown {
    fn open(cx: &mut TestAppContext, slider: &SetupSlider) -> Self {
        let (host, handle) = onboarding_window(cx);
        crate::look::note_liquid_glass_available(true);
        handle.with_view(cx, |view, _, cx| {
            view.change(
                patch(&[
                    ("interfaceStyle", serde_json::json!("glass")),
                    ("glassTintWithTheme", serde_json::json!(true)),
                    ("glassTintAmount", serde_json::json!(0.5)),
                    ("pageFrame", serde_json::json!(6.0)),
                    ("borderlessMode", serde_json::json!(false)),
                ]),
                true,
                cx,
            );
        });
        show_question(cx, handle, slider.question);
        let visual = VisualTestContext::from_window(handle.into(), cx);
        SliderShown {
            host,
            handle,
            visual,
        }
    }

    fn saved(&self, slider: &SetupSlider) -> f64 {
        (slider.setting)(&self.host.store().snapshot().settings)
    }

    fn question(&self) -> Option<QuestionId> {
        self.handle
            .read_view(&self.visual, |view, _| view.current())
    }

    fn press(&mut self, key: &str) {
        self.visual.simulate_keystrokes(key);
        self.visual.run_until_parked();
    }

    fn ringed(&mut self, slider: &SetupSlider) -> bool {
        let ring = self.visual.debug_bounds("focus-ring");
        let track = self.visual.debug_bounds(slider.selector);
        ring.zip(track)
            .is_some_and(|(ring, track)| ring.contains(&track.center()))
    }

    fn focus(&mut self, slider: &SetupSlider) {
        let (id, node) = spoken(&mut self.visual, slider.label);
        assert!(node.supports_action(A11yAction::Focus), "{}", slider.label);
        self.visual.update(|window, cx| {
            window.perform_a11y_action_with_data_for_tests(id, A11yAction::Focus, None, cx);
        });
        self.visual.run_until_parked();
        assert!(self.ringed(slider), "{} takes the focus", slider.label);
    }
}

#[gpui::test]
fn assistive_technology_reads_and_sets_the_setup_sliders(cx: &mut TestAppContext) {
    for (slider, first, last) in [(&TINT, 0.0, 100.0), (&THICKNESS, 0.0, 12.0)] {
        let mut shown = SliderShown::open(cx, slider);
        for number in [last, first, last / 4.0] {
            let text = format!("{number}{}", slider.unit);
            let (node, _) = spoken(&mut shown.visual, slider.label);
            ask(
                &mut shown.visual,
                node,
                Some(ActionData::Value(text.as_str().into())),
            );
            let (_, node) = spoken(&mut shown.visual, slider.label);
            assert_eq!(node.value(), Some(text.as_str()), "{}", slider.label);
            assert_eq!(shown.saved(slider), number, "{}", slider.label);
            assert!(node.supports_action(A11yAction::Increment));
            assert!(node.supports_action(A11yAction::Decrement));
        }
    }
}

#[gpui::test]
fn the_keyboard_moves_a_focused_setup_slider(cx: &mut TestAppContext) {
    for (slider, step, last) in [(&TINT, 10.0, 100.0), (&THICKNESS, 1.0, 12.0)] {
        let mut shown = SliderShown::open(cx, slider);
        shown.focus(slider);
        let start = shown.saved(slider);
        for (key, value) in [
            ("right", start + step),
            ("up", start + 2.0 * step),
            ("left", start + step),
            ("down", start),
            ("end", last),
            ("right", last),
            ("home", 0.0),
            ("left", 0.0),
        ] {
            shown.press(key);
            assert_eq!(shown.saved(slider), value, "{} after {key}", slider.label);
        }
        assert_eq!(shown.question(), Some(slider.question));
        assert!(shown.ringed(slider), "{} keeps the focus", slider.label);
    }
}

#[gpui::test]
fn a_setup_slider_used_with_the_pointer_leaves_the_arrow_keys_to_the_questions(
    cx: &mut TestAppContext,
) {
    for slider in [&TINT, &THICKNESS] {
        let mut shown = SliderShown::open(cx, slider);
        let track = shown
            .visual
            .debug_bounds(slider.selector)
            .expect("the slider is drawn");
        let before = shown.saved(slider);
        let at = gpui::point(track.right() - track.size.width / 4.0, track.center().y);
        shown.visual.simulate_click(at, Modifiers::none());
        shown.visual.run_until_parked();
        let clicked = shown.saved(slider);
        assert!(clicked > before, "{} follows the pointer", slider.label);
        assert!(!shown.ringed(slider));
        shown.press("down");
        assert_ne!(shown.question(), Some(slider.question), "{}", slider.label);
        assert_eq!(shown.saved(slider), clicked, "{}", slider.label);
    }
}

#[gpui::test]
fn the_questions_get_the_arrow_keys_back_when_a_focused_setup_slider_goes(cx: &mut TestAppContext) {
    let mut shown = SliderShown::open(cx, &TINT);
    shown.focus(&TINT);
    let tint = "Tint glass with your theme color";
    assert!(press(cx, shown.handle.into(), Role::CheckBox, tint));
    cx.run_until_parked();
    assert!(shown.visual.debug_bounds(TINT.selector).is_none());
    shown.press("down");
    assert_ne!(shown.question(), Some(QuestionId::Style));

    let mut shown = SliderShown::open(cx, &THICKNESS);
    shown.focus(&THICKNESS);
    shown.press("pagedown");
    let next = shown.question();
    assert_ne!(next, Some(QuestionId::Frame));
    shown.press("up");
    assert_eq!(shown.question(), Some(QuestionId::Frame), "from {next:?}");
}
