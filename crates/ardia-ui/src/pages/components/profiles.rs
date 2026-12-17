use super::*;
use crate::msg::Emit;
use crate::primitives::text_input::TextInput;
use crate::sidebar::profile_wheel::{self, Pose};
use crate::window::chrome::ChromeUi;
use ardia_state::ProfileId;
use ardia_state::profiles::Profile;
use ardia_state::windows::{BrowserWindow, WindowKind};
use gpui::{AnyElement, Entity};
use std::sync::Arc;

const STAGE_HEIGHT: f32 = 300.0;
const CORNER_STAGE: (f32, f32) = (420.0, 300.0);
const SIDEBAR: f32 = 260.0;
const FAUX_ROWS: usize = 6;

#[derive(Clone, Copy)]
enum Mark {
    Letter,
    Emoji(&'static str),
    Symbol(&'static str),
}

#[derive(Clone, Copy)]
enum Strip {
    Sidebar,
    TopTabs,
}

#[derive(Clone, Copy)]
pub(super) struct Case {
    title: &'static str,
    detail: &'static str,
    people: &'static [(&'static str, Mark)],
    active: usize,
    width: f32,
    pose: Option<Pose>,
    update: bool,
    one_color: bool,
    strip: Strip,
}

const MIXED: &[(&str, Mark)] = &[
    ("Work", Mark::Emoji("💼")),
    ("Home", Mark::Letter),
    ("Gaming", Mark::Symbol("gamecontroller.fill")),
    ("Reading", Mark::Emoji("📚")),
];

const EMOJI: &[(&str, Mark)] = &[
    ("Work", Mark::Emoji("💼")),
    ("Home", Mark::Emoji("🏠")),
    ("Travel", Mark::Emoji("✈️")),
    ("Money", Mark::Emoji("💰")),
    ("Music", Mark::Emoji("🎧")),
    ("Science", Mark::Emoji("🔬")),
    ("Family", Mark::Emoji("👪")),
];

const MANY: &[(&str, Mark)] = &[
    ("Work", Mark::Emoji("💼")),
    ("Home", Mark::Emoji("🏠")),
    ("Travel", Mark::Emoji("✈️")),
    ("Money", Mark::Emoji("💰")),
    ("Music", Mark::Emoji("🎧")),
    ("Science", Mark::Emoji("🔬")),
    ("Family", Mark::Emoji("👪")),
    ("Laptop", Mark::Emoji("💻")),
    ("School", Mark::Emoji("🎓")),
    ("Side project", Mark::Emoji("🚀")),
    ("Gaming", Mark::Emoji("🎮")),
    ("Reading", Mark::Emoji("📚")),
];

const LETTERS: &[(&str, Mark)] = &[
    ("Work", Mark::Letter),
    ("Side project", Mark::Letter),
    ("School", Mark::Letter),
    ("Sales", Mark::Letter),
    ("Dev", Mark::Letter),
    ("dev ops", Mark::Letter),
];

const LONG: &[(&str, Mark)] = &[
    ("Personal browsing and errands", Mark::Letter),
    ("Work", Mark::Emoji("💼")),
    ("Home", Mark::Emoji("🏠")),
    ("Client: Northwind Traders design review", Mark::Letter),
];

const PAIR: &[(&str, Mark)] = &[("Work", Mark::Letter), ("Home", Mark::Emoji("🏠"))];

const fn case(
    title: &'static str,
    detail: &'static str,
    people: &'static [(&'static str, Mark)],
) -> Case {
    Case {
        title,
        detail,
        people,
        active: 0,
        width: SIDEBAR,
        pose: Some(Pose {
            scroll: None,
            hot: None,
        }),
        update: false,
        one_color: false,
        strip: Strip::Sidebar,
    }
}

const fn hot(mut case: Case, index: usize) -> Case {
    case.pose = Some(Pose {
        hot: Some(index),
        scroll: match case.pose {
            Some(pose) => pose.scroll,
            None => None,
        },
    });
    case
}

const fn scrolled(mut case: Case, to: f32) -> Case {
    case.pose = Some(Pose {
        scroll: Some(to),
        hot: match case.pose {
            Some(pose) => pose.hot,
            None => None,
        },
    });
    case
}

const fn active(mut case: Case, index: usize) -> Case {
    case.active = index;
    case
}

const fn wide(mut case: Case, width: f32) -> Case {
    case.width = width;
    case
}

const fn live(mut case: Case) -> Case {
    case.pose = None;
    case
}

const fn top(mut case: Case) -> Case {
    case.strip = Strip::TopTabs;
    case
}

pub(super) const CASES: &[Case] = &[
    live(case(
        "Live",
        "Rest on the dots to open, scroll to spin",
        MANY,
    )),
    case("Two profiles", "Smallest wheel, centered", PAIR),
    active(
        hot(
            case(
                "Mixed faces",
                "Emoji, letter and symbol, second active",
                MIXED,
            ),
            2,
        ),
        1,
    ),
    hot(
        case("Seven emoji", "Fills the arc, middle tile lit", EMOJI),
        3,
    ),
    case(
        "Twelve, at the start",
        "Opens on the first profile, far end fades",
        MANY,
    ),
    scrolled(
        case("Twelve, at the end", "Scrolled to the last profile", MANY),
        11.0,
    ),
    hot(
        scrolled(
            case(
                "Twelve, middle",
                "Lit tile one slot from the faded end",
                MANY,
            ),
            5.0,
        ),
        7,
    ),
    hot(
        case(
            "Clashing letters",
            "Two-letter initials where first letters match",
            LETTERS,
        ),
        1,
    ),
    Case {
        one_color: true,
        ..hot(
            case(
                "One color",
                "Every profile shares the default color",
                LETTERS,
            ),
            4,
        )
    },
    hot(
        case(
            "Long names, left end",
            "Label stays inside the sidebar",
            LONG,
        ),
        0,
    ),
    hot(
        case(
            "Long names, right end",
            "Label stays inside the sidebar",
            LONG,
        ),
        3,
    ),
    hot(
        wide(
            case("Narrow sidebar", "180pt, fewer slots per side", MANY),
            180.0,
        ),
        2,
    ),
    hot(
        wide(
            case("Wide sidebar", "400pt, three slots per side", MANY),
            400.0,
        ),
        4,
    ),
    Case {
        update: true,
        ..hot(
            case(
                "Update in the footer",
                "Wheel keeps clear of the update button",
                EMOJI,
            ),
            2,
        )
    },
    live(top(case(
        "Top tabs, live",
        "Rest on the pill to open",
        MANY,
    ))),
    top(case("Top tabs", "Quarter arc from the profile pill", MIXED)),
    hot(
        top(case("Top tabs, many", "Lit tile labelled outward", MANY)),
        4,
    ),
];

pub(super) struct ProfileWheelState {
    input: Option<Entity<TextInput>>,
    hosts: Vec<Arc<crate::MockUiHost>>,
}

impl Default for ProfileWheelState {
    fn default() -> Self {
        ProfileWheelState {
            input: None,
            hosts: Vec::new(),
        }
    }
}

fn state_for(case: &Case) -> Arc<ardia_state::BrowserState> {
    let mut state = ardia_state::BrowserState::default();
    let colors = ProfileColor::ALL;
    let mut profiles = ardia_state::state::ProfileMap::new();
    let mut order = Vec::new();
    for (index, (name, mark)) in case.people.iter().enumerate() {
        let id = ProfileId::from(format!("gallery-profile-{index}"));
        let color = if case.one_color {
            ProfileColor::Neutral
        } else {
            colors[index % colors.len()]
        };
        let mut profile = Profile::new(id.clone(), *name, color, 0);
        profile.icon = match mark {
            Mark::Letter => None,
            Mark::Emoji(emoji) => Some((*emoji).to_owned()),
            Mark::Symbol(name) => Some(crate::icon_picker::symbols::symbol_icon(name)),
        };
        profiles.insert(id.clone(), Arc::new(profile));
        order.push(id);
    }
    state.profiles = Arc::new(profiles);
    state.profile_order = Arc::new(order);
    Arc::new(state)
}

fn window_for(index: usize, case: &Case) -> Arc<BrowserWindow> {
    Arc::new(BrowserWindow::new(
        format!("gallery-wheel-{index}").into(),
        WindowKind::Main,
        format!("gallery-profile-{}", case.active).into(),
        0,
    ))
}

fn faux_rows(p: &Palette) -> Div {
    stack().gap(px(space::S)).children((0..FAUX_ROWS).map(|_| {
        row()
            .gap(px(space::M))
            .child(
                div()
                    .size(px(14.0))
                    .rounded(px(radius::control()))
                    .bg(p.panel_text.supporting.opacity(0.4)),
            )
            .child(
                TextRole::Supporting
                    .apply(div())
                    .text_color(p.panel_text.supporting)
                    .child("New Tab"),
            )
    }))
}

impl Gallery {
    fn wheel_stage(
        &mut self,
        index: usize,
        case: &Case,
        look: &Look,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let p = &look.p;
        let state = state_for(case);
        let window = window_for(index, case);
        let input = self
            .profile_wheel
            .input
            .get_or_insert_with(|| cx.new(|cx| TextInput::new("", cx)))
            .clone();
        while self.profile_wheel.hosts.len() <= index {
            self.profile_wheel.hosts.push(crate::MockUiHost::fresh());
        }
        let mock = self.profile_wheel.hosts[index].clone();
        mock.set_pending_update(
            case.update
                .then(|| crate::host::PendingUpdate::ready("0.2.53")),
        );
        let host: Arc<dyn crate::UiHost> = mock;
        let mut layout = self.layout;
        layout.sidebar_width = case.width;
        if case.update {
            layout.layout = ardia_state::model::EffectiveLayout::ArcSidebar;
        }
        let emit = Emit::new(cx.weak_entity(), |_, _, _, _| {});
        let chrome = Chrome {
            state: &state,
            window: &window,
            look,
            p: &look.p,
            layout: &layout,
            emit: &emit,
            host: &host,
            ui: &ChromeUi::default(),
            active: None,
            rename_input: &input,
            sections: &Default::default(),
            toast_focus: None,
            drag_source: Default::default(),
        };
        profile_wheel::hold(window.id.as_str(), case.pose);
        let body = match case.strip {
            Strip::Sidebar => div()
                .relative()
                .w(px(case.width))
                .h(px(STAGE_HEIGHT))
                .px(px(ardia_theme::layout::sidebar::INSET))
                .pt(px(space::L))
                .flex()
                .flex_col()
                .justify_between()
                .bg(p.panel)
                .rounded(px(radius::PANEL))
                .child(faux_rows(p))
                .children(crate::sidebar::footer::footer(&chrome, case.active as f32)),
            Strip::TopTabs => {
                let pill = profile_wheel::pill(
                    &chrome,
                    crate::sidebar::header::profile_indicator(&chrome, PILL_ROOM),
                );
                div()
                    .relative()
                    .w(px(CORNER_STAGE.0))
                    .h(px(CORNER_STAGE.1))
                    .bg(p.panel)
                    .rounded(px(radius::PANEL))
                    .child(row().justify_end().p(px(space::M)).child(pill))
            }
        };
        stack()
            .child(TextRole::Label.apply(div()).child(case.title))
            .child(caption(p, case.detail))
            .child(body)
            .into_any_element()
    }

    pub(super) fn profile_switcher(&mut self, look: &Look, cx: &mut Context<Self>) -> Div {
        let chrome = look.ink();
        let p = &look.p;
        let stages: Vec<AnyElement> = CASES
            .iter()
            .enumerate()
            .map(|(index, case)| self.wheel_stage(index, case, chrome, cx))
            .collect();
        stack()
            .gap(px(space::XXL))
            .child(caption(
                p,
                "Every profile switcher state, held open. Use the theme, glass and contrast controls above to check each look.",
            ))
            .child(row().items_start().gap(px(space::XXL)).children(stages))
    }
}

const PILL_ROOM: f32 = 28.0;
