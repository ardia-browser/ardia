use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::rc::Rc;

use gpui::{
    AnyElement, App, FocusHandle, FontWeight, IntoElement, KeyDownEvent, ParentElement, RenderOnce,
    SharedString, Styled, Window, div, prelude::*,
};

use crate::library::model::{ItemKey, LibraryFocus, LibraryMsg, LibraryUi, Section};
use crate::msg::{Emit, Msg};
use crate::primitives::a11y::{Accessible, Role};
use crate::primitives::tokens::type_size;
use crate::scale::px;
use crate::window::chrome::Chrome;

pub const PAD: f32 = 8.0;
pub const ROW: f32 = 46.0;
pub const DAY_HEADER: f32 = 30.0;
pub const HEADER_GAP: f32 = 4.0;
pub const ROW_PAD: f32 = 9.0;
pub const ICON_GAP: f32 = 8.0;
pub const FAVICON: f32 = 16.0;
pub const FILE_ICON: f32 = 22.0;
pub const THUMB_RADIUS: f32 = 4.0;
pub const END_PAD: f32 = 12.0;
pub const MISSING_OPACITY: f32 = 0.45;
pub const ROW_RADIUS: f32 = 8.0;
pub const ROW_BUTTON: f32 = 24.0;
pub const GRID_GAP: f32 = 8.0;
pub const GRID_COLUMNS: usize = 2;
pub const EMPTY_LIFT: f32 = 40.0;
pub const SEARCH_GAP: f32 = 8.0;
pub const HEADER_ROW_GAP: f32 = 6.0;

pub fn search_height() -> f32 {
    ardia_theme::layout::sidebar::field_height()
}

pub fn row_radius() -> f32 {
    ardia_theme::theme_look::themed_radius("row").unwrap_or(ROW_RADIUS)
}

pub type Opener = Rc<dyn Fn(usize, &mut Window, &mut App)>;

pub struct Body {
    pub element: AnyElement,
    pub keys: Rc<[ItemKey]>,
    pub columns: usize,
    pub open: Option<Opener>,
    pub rename: Option<Opener>,
    pub delete: Option<Opener>,
}

impl Body {
    pub fn still(element: AnyElement) -> Body {
        Body {
            element,
            keys: Rc::from(Vec::new()),
            columns: 1,
            open: None,
            rename: None,
            delete: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Scope {
    List,
    Rail,
}

struct Shown {
    keys: Rc<[ItemKey]>,
    list: SharedString,
    section: Section,
}

pub type KeyHandler = Rc<dyn Fn(&KeyDownEvent, &mut Window, &mut App) -> bool>;

crate::window::forget::window_state! {
    static SHOWN: HashMap<String, Shown>;
    static FOCUS: HashMap<(String, Scope), FocusHandle>;
}

pub fn slot_key(key: &ItemKey) -> SharedString {
    let mut hasher = DefaultHasher::new();
    key.hash(&mut hasher);
    let tag = match key {
        ItemKey::Download(_) => 'd',
        ItemKey::File(_) => 'f',
        ItemKey::Profile(_) => 'p',
        ItemKey::History(_) => 'h',
        ItemKey::Tab(_) => 't',
    };
    SharedString::from(format!("{tag}{:016x}", hasher.finish()))
}

crate::window::forget::window_state! {
    static LIST_KEYS: HashMap<String, [SharedString; 4]>;
}

fn list_keys_for(window: &str) -> [SharedString; 4] {
    Section::ALL
        .map(|section| SharedString::from(format!("library-list:{window}:{}", section.title())))
}

pub fn list_key(window: &str, section: Section) -> SharedString {
    LIST_KEYS.with(|cell| {
        crate::primitives::keyed::with_slot_or(
            &mut cell.borrow_mut(),
            window,
            || list_keys_for(window),
            |keys| keys[section.order()].clone(),
        )
    })
}

pub fn first_key(window: &str) -> Option<ItemKey> {
    SHOWN.with(|cell| {
        cell.borrow()
            .get(window)
            .and_then(|shown| shown.keys.first().cloned())
    })
}

pub fn shown_section(window: &str) -> Option<Section> {
    SHOWN.with(|cell| cell.borrow().get(window).map(|shown| shown.section))
}

fn note_shown(window: &str, keys: Rc<[ItemKey]>, list: SharedString, section: Section) {
    SHOWN.with(|cell| {
        cell.borrow_mut().insert(
            window.to_owned(),
            Shown {
                keys,
                list,
                section,
            },
        );
    });
}

pub fn focus_of(window: &str, scope: Scope) -> Option<FocusHandle> {
    FOCUS.with(|cell| cell.borrow().get(&(window.to_owned(), scope)).cloned())
}

pub fn reveal(window: &str, key: &ItemKey) {
    let list = SHOWN.with(|cell| cell.borrow().get(window).map(|shown| shown.list.clone()));
    if let Some(list) = list {
        crate::primitives::virtual_list::scroll_to(
            &list,
            &slot_key(key),
            crate::primitives::virtual_list::Align::Nearest,
        );
    }
}

pub fn forget_window(window: &str, host: &dyn crate::host::UiHost) {
    SHOWN.with(|cell| cell.borrow_mut().remove(window));
    FOCUS.with(|cell| cell.borrow_mut().retain(|(owner, _), _| owner != window));
    for section in Section::ALL {
        crate::primitives::virtual_list::forget(&list_key(window, section));
    }
    crate::library::folder::forget_window(window, host);
    crate::library::filter_pill::forget_window(window);
    crate::library::media::forget_window(window);
    crate::library::thumbs::forget_window(window);
    crate::library::downloads::forget_window(window);
    crate::library::history::forget_window(window);
    crate::library::motion::forget_window(window);
    crate::library::rail::forget_window(window);
    crate::library::footer_button::forget_window(window);
    crate::library::views::forget_window(window);
    crate::library::details::forget_window(window);
    PANEL_IN.with(|cell| cell.borrow_mut().remove(window));
    LIST_KEYS.with(|cell| cell.borrow_mut().remove(window));
}

pub fn prune(state: &ardia_state::BrowserState, host: &dyn crate::host::UiHost) {
    let closed: Vec<String> = SHOWN.with(|cell| {
        cell.borrow()
            .keys()
            .filter(|window| state.window(window).is_none())
            .cloned()
            .collect()
    });
    for window in closed {
        forget_window(&window, host);
    }
    crate::library::folder::prune(state, host);
}

pub fn index_of(keys: &[ItemKey], cursor: Option<&ItemKey>) -> Option<usize> {
    let cursor = cursor?;
    keys.iter().position(|key| key == cursor)
}

#[derive(IntoElement)]
pub struct KeyScope {
    id: SharedString,
    window: String,
    scope: Scope,
    label: SharedString,
    child: AnyElement,
    on_key: KeyHandler,
}

impl KeyScope {
    pub fn new(
        window: &str,
        scope: Scope,
        label: impl Into<SharedString>,
        child: AnyElement,
        on_key: KeyHandler,
    ) -> KeyScope {
        let tag = match scope {
            Scope::List => "list",
            Scope::Rail => "rail",
        };
        KeyScope {
            id: SharedString::from(format!("library-{tag}-keys:{window}")),
            window: window.to_owned(),
            scope,
            label: label.into(),
            child,
            on_key,
        }
    }
}

impl RenderOnce for KeyScope {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let handle = window
            .use_keyed_state(self.id.clone(), cx, |_, cx| cx.focus_handle())
            .read(cx)
            .clone();
        FOCUS.with(|cell| {
            cell.borrow_mut()
                .insert((self.window.clone(), self.scope), handle.clone());
        });
        let on_key = self.on_key;
        let role = match self.scope {
            Scope::List => Role::List,
            Scope::Rail => Role::TabList,
        };
        div()
            .id(self.id)
            .a11y(role, self.label)
            .track_focus(&handle)
            .size_full()
            .on_key_down(move |event, window, cx| {
                if on_key(event, window, cx) {
                    cx.stop_propagation();
                }
            })
            .child(self.child)
    }
}

#[derive(IntoElement)]
pub struct Effects {
    emit: Emit,
    msgs: Vec<Msg>,
    animate: bool,
}

impl Effects {
    pub fn new(emit: &Emit, msgs: Vec<Msg>, animate: bool) -> Effects {
        Effects {
            emit: emit.clone(),
            msgs,
            animate,
        }
    }
}

impl RenderOnce for Effects {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        for msg in self.msgs {
            self.emit.defer(msg, window, cx);
        }
        if self.animate {
            window.request_animation_frame();
        }
        div().absolute()
    }
}

fn list_keys(
    window: String,
    keys: Rc<[ItemKey]>,
    columns: usize,
    cursor: Option<ItemKey>,
    (open, rename, delete): (Option<Opener>, Option<Opener>, Option<Opener>),
    emit: Emit,
) -> KeyHandler {
    use crate::library::keys::{cursor_step, deletes_item, list_step, opens_item, plain_key};
    Rc::new(move |event, window_handle, cx| {
        let keystroke = &event.keystroke;
        if plain_key(keystroke) == Some("escape") {
            emit.send(
                Msg::Library(LibraryMsg::Close(crate::library::ExitCause::Escape)),
                window_handle,
                cx,
            );
            return true;
        }
        let at = index_of(&keys, cursor.as_ref());
        if deletes_item(keystroke)
            && let Some(delete) = delete.as_ref()
        {
            if let Some(at) = at {
                delete(at, window_handle, cx);
            }
            return true;
        }
        if plain_key(keystroke) == Some("enter")
            && let (Some(at), Some(rename)) = (at, rename.as_ref())
        {
            rename(at, window_handle, cx);
            return true;
        }
        if opens_item(keystroke) {
            if let (Some(at), Some(open)) = (at, open.as_ref()) {
                open(at, window_handle, cx);
            }
            return at.is_some();
        }
        let Some(step) = list_step(keystroke) else {
            return false;
        };
        let Some(next) = cursor_step(at, keys.len(), columns, step) else {
            return true;
        };
        let Some(key) = keys.get(next).cloned() else {
            return true;
        };
        reveal(&window, &key);
        emit.send(
            Msg::Library(LibraryMsg::Cursor(Some(key))),
            window_handle,
            cx,
        );
        emit.send(
            Msg::Library(LibraryMsg::Focus(LibraryFocus::List)),
            window_handle,
            cx,
        );
        true
    })
}

#[derive(Clone, Debug, PartialEq)]
pub struct PanelIn {
    pub section: Section,
    pub filter: Option<crate::library::MediaKind>,
    pub page_at: Option<std::time::Instant>,
    pub down: bool,
    pub content_at: Option<std::time::Instant>,
    pub view: ardia_state::settings::LibraryView,
    pub scope: Option<ardia_state::ProfileId>,
    pub edge: crate::library::motion::Fade,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Entered {
    pub opacity: f32,
    pub shift: f32,
    pub edge: f32,
    pub moving: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Seen {
    pub section: Section,
    pub filter: Option<crate::library::MediaKind>,
    pub view: ardia_state::settings::LibraryView,
    pub scope: Option<ardia_state::ProfileId>,
    pub scrolled: bool,
}

crate::window::forget::window_state! {
    static PANEL_IN: HashMap<String, PanelIn>;
}

pub fn entered(window: &str, seen: Seen, now: std::time::Instant, still: bool) -> Entered {
    use crate::library::motion::Fade;
    PANEL_IN.with(|cell| {
        let mut panels = cell.borrow_mut();
        let start = (!still).then_some(now);
        if let Some(state) = panels.get_mut(window) {
            step_panel(state, seen, now, start, still);
            return entered_at(state, now);
        }
        let state = PanelIn {
            section: seen.section,
            filter: seen.filter,
            page_at: None,
            down: true,
            content_at: None,
            view: seen.view,
            scope: seen.scope,
            edge: Fade::new(seen.scrolled),
        };
        let shown = entered_at(&state, now);
        panels.insert(window.to_owned(), state);
        shown
    })
}

fn step_panel(
    state: &mut PanelIn,
    seen: Seen,
    now: std::time::Instant,
    start: Option<std::time::Instant>,
    still: bool,
) {
    if state.section != seen.section {
        state.down = seen.section.order() > state.section.order();
        state.section = seen.section;
        state.page_at = start;
        state.content_at = None;
    } else if state.filter != seen.filter || state.view != seen.view || state.scope != seen.scope {
        state.content_at = start;
    }
    state.filter = seen.filter;
    state.view = seen.view;
    if state.scope != seen.scope {
        state.scope = seen.scope;
    }
    state.edge.set(seen.scrolled, now, still);
}

fn entered_at(state: &PanelIn, now: std::time::Instant) -> Entered {
    use crate::library::motion::{PAGE_SHIFT, content_in, page_in};
    let page = page_in(state.page_at, now);
    let content = content_in(state.content_at, now);
    let (edge, edging) = state.edge.value(now);
    let sign = if state.down { 1.0 } else { -1.0 };
    Entered {
        opacity: page.min(content),
        shift: sign * PAGE_SHIFT * (1.0 - page),
        edge,
        moving: page < 1.0 || content < 1.0 || edging,
    }
}

pub const EDGE_BELOW: f32 = 16.0;
pub const EDGE_SOLID: f32 = 0.2;

fn scroll_edge(c: &Chrome, strength: f32) -> AnyElement {
    let fill = c.p.group_fill;
    div()
        .absolute()
        .top_0()
        .left(px(-PAD))
        .right(px(-PAD))
        .h(px(EDGE_BELOW))
        .opacity(strength)
        .bg(gpui::linear_gradient(
            180.0,
            gpui::linear_color_stop(fill, EDGE_SOLID),
            gpui::linear_color_stop(fill.opacity(0.0), 1.0),
        ))
        .into_any_element()
}

pub fn search_top(c: &Chrome) -> f32 {
    use ardia_theme::layout::lights;
    let centre = if c.layout.sidebar_shows_address() {
        lights::ARC_CENTER[1]
    } else {
        lights::center(c.layout.frame.inset, c.state.settings.compact_toolbar)[1]
    };
    (centre - search_height() / 2.0).max(PAD)
}

pub fn panel_width(c: &Chrome, ui: &LibraryUi) -> f32 {
    let target = ui.room.map_or(ui.morph.room, |room| room.to);
    let room = if target > crate::library::RAIL_WIDTH {
        target
    } else {
        let profiles = c
            .state
            .profile_order
            .iter()
            .filter(|id| !id.is_incognito())
            .count();
        crate::library::room_width(ui.section, profiles, c.layout.sidebar_width, c.layout.width)
    };
    room - crate::library::RAIL_WIDTH
}

pub fn tile_side(panel: f32) -> f32 {
    ((panel - 2.0 * PAD - GRID_GAP) / GRID_COLUMNS as f32)
        .floor()
        .max(1.0)
}

pub fn empty_title(section: Section, searching: bool) -> &'static str {
    if searching {
        return "No Results";
    }
    match section {
        Section::Media => "No Media",
        Section::Downloads => "No Downloads",
        Section::Profiles => "No Profiles",
        Section::History => "No History",
    }
}

pub fn empty_state(c: &Chrome, title: &'static str, action: Option<AnyElement>) -> AnyElement {
    let p = c.p;
    div()
        .id("library-empty")
        .debug_selector(|| "library-empty".into())
        .size_full()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(8.))
        .pb(px(EMPTY_LIFT))
        .child(
            div()
                .id("library-empty-title")
                .a11y(Role::Label, title)
                .text_size(px(type_size::title()))
                .font_weight(FontWeight::MEDIUM)
                .text_color(p.text_secondary)
                .child(title),
        )
        .children(action)
        .into_any_element()
}

pub fn day_header(c: &Chrome, title: &str) -> AnyElement {
    div()
        .h(px(DAY_HEADER))
        .w_full()
        .flex()
        .items_end()
        .pb(px(HEADER_GAP))
        .px(px(ROW_PAD))
        .text_size(px(type_size::caption()))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(c.p.text_secondary)
        .truncate()
        .child(SharedString::from(title.to_owned()))
        .into_any_element()
}

pub fn row_shell(
    c: &Chrome,
    id: SharedString,
    label: SharedString,
    lit: bool,
) -> gpui::Stateful<gpui::Div> {
    let p = *c.p;
    div()
        .id(id)
        .a11y_button(label)
        .h(px(ROW))
        .w_full()
        .rounded(px(row_radius()))
        .flex()
        .items_center()
        .gap(px(ICON_GAP))
        .pl(px(ROW_PAD))
        .pr(px(ROW_PAD))
        .map(|this| row_fill(this, &p, lit))
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ItemColors {
    pub rest: Option<gpui::Hsla>,
    pub hover: gpui::Hsla,
    pub outline: Option<gpui::Hsla>,
}

impl ItemColors {
    pub fn outline_width(&self) -> f32 {
        if self.outline.is_some() { 1.0 } else { 0.0 }
    }
}

fn themed_item(name: &str, dark: bool) -> Option<gpui::Hsla> {
    ardia_theme::theme_file::themed_color(name, dark).map(crate::primitives::theme_bridge::hsla)
}

pub fn item_colors(p: &crate::look::Palette) -> ItemColors {
    ItemColors {
        rest: themed_item("libraryItem", p.dark),
        hover: themed_item("libraryItemHover", p.dark).unwrap_or(p.tab_hover),
        outline: themed_item("libraryItemOutline", p.dark),
    }
}

pub fn row_fill(
    this: gpui::Stateful<gpui::Div>,
    p: &crate::look::Palette,
    lit: bool,
) -> gpui::Stateful<gpui::Div> {
    let (hover, pressed) = (p.tab_hover, p.tab_pressed);
    this.when(lit, |this| this.bg(hover))
        .when(!lit, |this| this.hover(move |style| style.bg(hover)))
        .active(move |style| style.bg(pressed))
}

pub fn item_fill(
    this: gpui::Stateful<gpui::Div>,
    p: &crate::look::Palette,
    lit: bool,
) -> gpui::Stateful<gpui::Div> {
    let colors = item_colors(p);
    let pressed = p.tab_pressed;
    this.when_some(colors.outline, |this, outline| {
        this.border_1().border_color(outline)
    })
    .when(lit, |this| this.bg(colors.hover))
    .when(!lit, |this| {
        this.when_some(colors.rest, |this, rest| this.bg(rest))
            .hover(move |style| style.bg(colors.hover))
    })
    .active(move |style| style.bg(pressed))
}

pub fn two_lines(
    c: &Chrome,
    title: SharedString,
    subtitle: SharedString,
    subtitle_color: gpui::Hsla,
    faded: bool,
    extra: Option<AnyElement>,
) -> AnyElement {
    let p = c.p;
    div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .child(
            div()
                .text_size(px(type_size::body()))
                .line_height(px(crate::primitives::tokens::line_height::body()))
                .text_color(if faded { p.text_secondary } else { p.text })
                .truncate()
                .child(title),
        )
        .children(extra)
        .child(
            div()
                .text_size(px(type_size::caption()))
                .line_height(px(crate::primitives::tokens::line_height::caption()))
                .text_color(subtitle_color)
                .truncate()
                .child(subtitle),
        )
        .into_any_element()
}

pub fn scrolled_list(
    c: &Chrome,
    section: Section,
    rows: AnyElement,
    handle: &gpui::ScrollHandle,
) -> AnyElement {
    div()
        .id(list_key(c.window.id.as_str(), section))
        .size_full()
        .overflow_y_scroll()
        .track_scroll(handle)
        .pb(px(PAD))
        .child(rows)
        .into_any_element()
}

fn header(c: &Chrome, ui: &LibraryUi, shown: Section, panel: f32) -> AnyElement {
    div()
        .flex_none()
        .w_full()
        .pt(px(search_top(c)))
        .pb(px(SEARCH_GAP))
        .flex()
        .flex_col()
        .gap(px(HEADER_ROW_GAP))
        .when(shown != Section::Profiles, |this| {
            this.child(crate::library::search::field(c, ui, shown))
        })
        .when(shown == Section::Media, |this| {
            this.child(crate::library::filter_pill::filter_pill(
                c,
                ui,
                panel - 2.0 * PAD,
            ))
        })
        .into_any_element()
}

fn section_body(c: &Chrome, ui: &LibraryUi, shown: Section, panel: f32, live: bool) -> Body {
    match shown {
        Section::Media => crate::library::media::body(c, ui, panel, live),
        Section::Downloads => crate::library::downloads::body(c, ui, panel),
        Section::Profiles => crate::library::profiles::body(c, ui),
        Section::History => crate::library::history::body(c, ui),
    }
}

pub fn panel(c: &Chrome, ui: &LibraryUi, shown: Section, lead: f32) -> AnyElement {
    let window = c.window.id.as_str();
    let width = panel_width(c, ui);
    let live = lead >= ardia_theme::motion::LIBRARY_FROM && crate::library::open(window);
    let body = section_body(c, ui, shown, width, live);
    let cursor = ui
        .cursor
        .as_ref()
        .filter(|cursor| body.keys.contains(cursor))
        .cloned();
    note_shown(
        window,
        Rc::clone(&body.keys),
        list_key(window, shown),
        shown,
    );
    let on_key = list_keys(
        window.to_owned(),
        Rc::clone(&body.keys),
        body.columns,
        cursor,
        (body.open.clone(), body.rename.clone(), body.delete.clone()),
        c.emit.clone(),
    );
    let takes_focus = crate::library::profile_edit::entering(
        window,
        shown == Section::Profiles && live && !body.keys.is_empty(),
    );
    let label = SharedString::from(shown.title());
    let scrolled = shown != Section::Profiles
        && f32::from(
            crate::primitives::virtual_list::owned_scroll_handle(list_key(window, shown), window)
                .offset()
                .y,
        ) < -0.5;
    let came = entered(
        window,
        Seen {
            section: shown,
            filter: ui.filter,
            view: crate::library::views::shown_view(c.state, shown),
            scope: crate::library::views::profile_filter_of(c.state, window, ui.profile.as_ref()),
            scrolled,
        },
        crate::sidebar::motion_clock::now(),
        crate::sidebar::motion_clock::still(),
    );
    div()
        .id(("library-panel-body", shown.order()))
        .size_full()
        .px(px(PAD))
        .flex()
        .flex_col()
        .child(header(c, ui, shown, width))
        .child(
            div()
                .flex_1()
                .min_h_0()
                .relative()
                .child(
                    div()
                        .id("library-panel-content")
                        .debug_selector(|| "library-panel-content".into())
                        .size_full()
                        .relative()
                        .top(px(came.shift))
                        .opacity(came.opacity)
                        .child(KeyScope::new(
                            window,
                            Scope::List,
                            label,
                            body.element,
                            on_key,
                        )),
                )
                .when(came.edge > 0.0, |this| {
                    this.child(scroll_edge(c, came.edge))
                }),
        )
        .when(came.moving, |this| {
            this.child(Effects::new(c.emit, Vec::new(), true))
        })
        .child(crate::library::downloads::switch_on_review(c, ui))
        .when(takes_focus, |this| {
            this.child(crate::library::profile_edit::TakeFocus {
                window_key: window.to_owned(),
                emit: c.emit.clone(),
            })
        })
        .into_any_element()
}

#[derive(Clone, Debug, PartialEq)]
pub enum Slot {
    Day(SharedString),
    Item(usize),
}

pub struct Listed<T> {
    pub items: Rc<[T]>,
    pub slots: Rc<[Slot]>,
    pub keys: Rc<[ItemKey]>,
    pub slot_keys: Rc<[SharedString]>,
    pub revision: u64,
}

pub const CARD_REVISION: u64 = 1 << 63;

pub fn card_revision(revision: u64) -> u64 {
    revision | CARD_REVISION
}

pub fn slot_keys_of(slots: &[Slot], keys: &[ItemKey]) -> Rc<[SharedString]> {
    slots
        .iter()
        .map(|slot| match slot {
            Slot::Day(title) => SharedString::from(format!("day:{title}")),
            Slot::Item(index) => slot_key(&keys[*index]),
        })
        .collect()
}

impl<T> Clone for Listed<T> {
    fn clone(&self) -> Self {
        Listed {
            items: Rc::clone(&self.items),
            slots: Rc::clone(&self.slots),
            keys: Rc::clone(&self.keys),
            slot_keys: Rc::clone(&self.slot_keys),
            revision: self.revision,
        }
    }
}

thread_local! {
    static REVISION: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

pub fn next_revision() -> u64 {
    REVISION.with(|cell| {
        let next = cell.get().wrapping_add(1);
        cell.set(next);
        next
    })
}

pub fn listed<T>(
    items: Vec<T>,
    now: i64,
    time_of: impl Fn(&T) -> Option<i64>,
    key_of: impl Fn(&T) -> ItemKey,
) -> Listed<T> {
    let groups = crate::library::days::day_groups(items, now, time_of);
    let count: usize = groups.iter().map(|group| group.items.len()).sum();
    let mut flat: Vec<T> = Vec::with_capacity(count);
    let mut slots: Vec<Slot> = Vec::with_capacity(count + groups.len());
    for group in groups {
        slots.push(Slot::Day(SharedString::from(group.title)));
        for item in group.items {
            slots.push(Slot::Item(flat.len()));
            flat.push(item);
        }
    }
    let keys: Rc<[ItemKey]> = flat.iter().map(&key_of).collect();
    let slot_keys = slot_keys_of(&slots, &keys);
    Listed {
        items: Rc::from(flat),
        slots: Rc::from(slots),
        keys,
        slot_keys,
        revision: next_revision(),
    }
}

pub fn today(now: i64) -> i64 {
    crate::library::days::day_start_in(now, &chrono::Local)
}

pub fn card_grid<'a, T>(
    list: SharedString,
    handle: &gpui::ScrollHandle,
    listed: &'a Listed<T>,
    height: f32,
) -> crate::primitives::virtual_list::VirtualList<'a> {
    use crate::primitives::virtual_list::{Columns, VirtualItem, virtual_list};
    virtual_list(list, handle)
        .items_with(
            card_revision(listed.revision),
            listed.slots.len(),
            move |at| match &listed.slots[at] {
                Slot::Day(_) => VirtualItem::header(listed.slot_keys[at].clone(), DAY_HEADER),
                Slot::Item(_) => VirtualItem::new(listed.slot_keys[at].clone(), height),
            },
        )
        .grid(Columns::Fixed(GRID_COLUMNS), height, GRID_GAP, GRID_GAP)
}

pub fn virtual_items<T>(
    listed: &Listed<T>,
) -> impl Fn(usize) -> crate::primitives::virtual_list::VirtualItem + '_ {
    move |at| match &listed.slots[at] {
        Slot::Day(_) => crate::primitives::virtual_list::VirtualItem::header(
            listed.slot_keys[at].clone(),
            DAY_HEADER,
        ),
        Slot::Item(_) => {
            crate::primitives::virtual_list::VirtualItem::new(listed.slot_keys[at].clone(), ROW)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ardia_state::ProfileId;
    use std::path::PathBuf;

    fn seen_at(section: Section) -> Seen {
        Seen {
            section,
            filter: None,
            view: ardia_state::settings::LibraryView::default(),
            scope: None,
            scrolled: false,
        }
    }

    #[test]
    fn a_section_switch_asks_for_frames_only_until_the_page_has_come_in() {
        let window = "frame-policy";
        let start = std::time::Instant::now();
        assert!(!entered(window, seen_at(Section::Media), start, false).moving);
        let moved = entered(window, seen_at(Section::History), start, false);
        assert!(moved.moving);
        let midway = start + std::time::Duration::from_millis(16);
        assert!(entered(window, seen_at(Section::History), midway, false).moving);
        let settled = start + std::time::Duration::from_secs(2);
        let rest = entered(window, seen_at(Section::History), settled, false);
        assert!(!rest.moving);
        assert_eq!((rest.opacity, rest.shift), (1.0, 0.0));
        PANEL_IN.with(|cell| cell.borrow_mut().remove(window));
    }

    #[test]
    fn reduce_motion_switches_sections_without_asking_for_a_frame() {
        let window = "frame-policy-still";
        let start = std::time::Instant::now();
        entered(window, seen_at(Section::Media), start, true);
        let jumped = entered(window, seen_at(Section::Profiles), start, true);
        assert!(!jumped.moving);
        assert_eq!((jumped.opacity, jumped.shift), (1.0, 0.0));
        PANEL_IN.with(|cell| cell.borrow_mut().remove(window));
    }

    #[test]
    fn every_kind_of_item_gets_its_own_stable_slot_key() {
        let keys = [
            ItemKey::Download("a".into()),
            ItemKey::File(PathBuf::from("a")),
            ItemKey::Profile(ProfileId::new("a")),
            ItemKey::History("a".into()),
        ];
        let slots: Vec<SharedString> = keys.iter().map(slot_key).collect();
        for (i, slot) in slots.iter().enumerate() {
            assert_eq!(slot, &slot_key(&keys[i]));
            assert!(slots.iter().filter(|other| *other == slot).count() == 1);
        }
    }

    #[test]
    fn a_file_with_a_name_that_is_not_utf8_still_has_a_key() {
        #[cfg(unix)]
        {
            use std::ffi::OsStr;
            use std::os::unix::ffi::OsStrExt;
            let odd = ItemKey::File(PathBuf::from(OsStr::from_bytes(b"/tmp/caf\xe9.png")));
            let plain = ItemKey::File(PathBuf::from("/tmp/caf\u{fffd}.png"));
            assert_ne!(slot_key(&odd), slot_key(&plain));
        }
    }

    #[test]
    fn grid_tiles_split_the_panel_into_two_columns() {
        assert_eq!(tile_side(264.0), 120.0);
        assert_eq!(tile_side(240.0), 108.0);
        assert_eq!(tile_side(0.0), 1.0);
    }

    #[test]
    fn the_search_field_matches_the_sidebar_field_height() {
        use ardia_theme::theme_look::{Metric, ThemeLook, set_thread_look};
        set_thread_look(ardia_theme::theme_look::ThreadLook::Clear);
        assert_eq!(search_height(), ardia_theme::layout::sidebar::FIELD_HEIGHT);
        let mut look = ThemeLook::default();
        look.tuned[Metric::FieldHeight as usize] = Some(36.0);
        set_thread_look(ardia_theme::theme_look::ThreadLook::Override(Box::new(
            look,
        )));
        assert_eq!(search_height(), 36.0);
        set_thread_look(ardia_theme::theme_look::ThreadLook::Inherit);
    }

    fn palette(dark: bool) -> crate::look::Palette {
        let theme = ardia_theme::Theme::preset(
            ardia_theme::ThemeFamily::Preset(ardia_theme::ProfileColor::Plum),
            dark,
        );
        crate::look::Palette::new(&theme, &theme.treatment(), ardia_theme::RgbaColor::WHITE)
    }

    #[test]
    fn with_no_theme_library_items_keep_todays_colours() {
        let _none = ardia_theme::theme_file::base_theme_here(None);
        for dark in [false, true] {
            let p = palette(dark);
            assert_eq!(
                item_colors(&p),
                ItemColors {
                    rest: None,
                    hover: p.tab_hover,
                    outline: None,
                }
            );
            assert_eq!(item_colors(&p).outline_width(), 0.0);
        }
    }

    #[test]
    fn a_theme_with_library_roles_fills_outlines_and_hovers_items_with_them() {
        use crate::primitives::theme_bridge::hsla;
        use ardia_theme::RgbaColor;
        let theme = ardia_theme::theme_file::parse_theme_file(
            "t.json",
            r##"{"light":{"libraryItem":"#00001712","libraryItemHover":"#0000171F","libraryItemOutline":"#00000008"}}"##,
        );
        assert!(theme.problems.is_empty(), "{:?}", theme.problems);
        let _themed = ardia_theme::theme_file::base_theme_here(theme.roles);
        let light = palette(false);
        assert_eq!(
            item_colors(&light),
            ItemColors {
                rest: Some(hsla(RgbaColor::hexa(0x00001712))),
                hover: hsla(RgbaColor::hexa(0x0000171F)),
                outline: Some(hsla(RgbaColor::hexa(0x00000008))),
            }
        );
        assert_eq!(item_colors(&light).outline_width(), 1.0);
        let dark = palette(true);
        assert_eq!(
            item_colors(&dark),
            ItemColors {
                rest: None,
                hover: dark.tab_hover,
                outline: None,
            },
            "a role set only for light leaves dark as today"
        );
    }

    #[test]
    fn empty_states_say_what_is_missing_in_two_words() {
        assert_eq!(empty_title(Section::Media, false), "No Media");
        assert_eq!(empty_title(Section::Downloads, false), "No Downloads");
        assert_eq!(empty_title(Section::Profiles, false), "No Profiles");
        assert_eq!(empty_title(Section::History, false), "No History");
        assert_eq!(empty_title(Section::History, true), "No Results");
    }

    #[test]
    fn days_become_headers_above_their_items_newest_first() {
        let day = 86_400_000_i64;
        let now = today(10 * day) + 12 * 3_600_000;
        let items = vec![now - day, now - 60_000, now];
        let listed = listed(
            items,
            now,
            |at| Some(*at),
            |at| ItemKey::History(at.to_string()),
        );
        assert_eq!(listed.slots.len(), 5);
        assert!(matches!(&listed.slots[0], Slot::Day(title) if title.as_ref() == "Today"));
        assert_eq!(listed.slots[1], Slot::Item(0));
        assert_eq!(listed.items[0], now);
        assert!(matches!(&listed.slots[3], Slot::Day(title) if title.as_ref() == "Yesterday"));
        assert_eq!(listed.keys.len(), 3);
        assert_ne!(listed.revision, next_revision());
    }

    #[test]
    fn a_cursor_that_left_the_list_is_not_found() {
        let keys = vec![ItemKey::History("a".into()), ItemKey::History("b".into())];
        assert_eq!(
            index_of(&keys, Some(&ItemKey::History("b".into()))),
            Some(1)
        );
        assert_eq!(index_of(&keys, Some(&ItemKey::History("z".into()))), None);
        assert_eq!(index_of(&keys, None), None);
    }
}

#[cfg(test)]
mod in_window {
    use std::time::Duration;

    use ardia_state::Action;
    use ardia_state::settings::SettingsPatch;
    use gpui::TestAppContext;

    use crate::library::model::Section;
    use crate::sidebar::motion_clock;
    use crate::tests::support::Browser;

    fn library_on(browser: &Browser, cx: &mut TestAppContext, on: bool) {
        browser.act(
            cx,
            Action::UpdateSettings {
                patch: SettingsPatch::new().set("sidebarLibrary", on),
                from_sync: false,
            },
        );
        browser.redraw(cx);
    }

    fn settle(browser: &Browser, cx: &mut TestAppContext) {
        motion_clock::step_by_hand();
        for _ in 0..90 {
            motion_clock::advance(Duration::from_millis(16));
            browser.redraw(cx);
        }
        motion_clock::run_freely();
    }

    fn open_library(browser: &Browser, cx: &mut TestAppContext) {
        browser
            .handle
            .update(cx, |view, window, cx| {
                view.run_command("toggleLibrary", window, cx)
            })
            .expect("the window is open");
        cx.run_until_parked();
        settle(browser, cx);
    }

    fn section(browser: &Browser, cx: &mut TestAppContext) -> Section {
        browser.view(cx, |view| view.ui.library.section)
    }

    #[gpui::test]
    fn the_setting_puts_the_library_button_where_downloads_was(cx: &mut TestAppContext) {
        let browser = Browser::open(cx);
        browser.redraw(cx);
        assert!(browser.bounds(cx, "library-button").is_none());
        library_on(&browser, cx, true);
        assert!(browser.bounds(cx, "library-button").is_some());
        assert!(browser.bounds(cx, "downloads-button").is_none());
        library_on(&browser, cx, false);
        assert!(browser.bounds(cx, "library-button").is_none());
    }

    fn show_downloads_as(browser: &Browser, cx: &mut TestAppContext, view: &'static str) {
        browser.act(
            cx,
            Action::UpdateSettings {
                patch: SettingsPatch::new().set(
                    "sidebarLibraryViews",
                    serde_json::json!({ "downloads": view }),
                ),
                from_sync: false,
            },
        );
        browser.redraw(cx);
    }

    #[gpui::test]
    fn switching_a_long_download_list_from_cards_to_rows_lays_out_rows_on_the_first_frame(
        cx: &mut TestAppContext,
    ) {
        let browser = Browser::open(cx);
        for at in 0..400 {
            let mut download = crate::library::items::sample_download(&format!("d{at}"));
            download.start_time = Some(1_000.0 + f64::from(at) * 3_600.0);
            browser.act(
                cx,
                Action::UpsertDownload {
                    download: Box::new(download),
                },
            );
        }
        library_on(&browser, cx, true);
        open_library(&browser, cx);
        browser.click(cx, "library-rail-downloads");
        settle(&browser, cx);
        let list = super::list_key(browser.window.as_str(), Section::Downloads);
        show_downloads_as(&browser, cx, "cards");
        let is_row = |h: &f32| *h == super::ROW || *h == super::DAY_HEADER;
        let cards = crate::primitives::virtual_list::item_heights(&list);
        assert!(cards.iter().any(|h| !is_row(h)), "{:?}", &cards[..8]);
        show_downloads_as(&browser, cx, "list");
        let rows = crate::primitives::virtual_list::item_heights(&list);
        assert!(rows.len() > 400);
        assert!(
            rows.iter().all(is_row),
            "rows kept card heights: {:?}",
            &rows[..8]
        );
        show_downloads_as(&browser, cx, "cards");
        let again = crate::primitives::virtual_list::item_heights(&list);
        assert_eq!(again, cards);
    }

    #[gpui::test]
    fn the_library_shows_its_rail_and_search_and_switches_sections(cx: &mut TestAppContext) {
        let browser = Browser::open(cx);
        library_on(&browser, cx, true);
        open_library(&browser, cx);
        assert!(crate::library::open(browser.window.as_str()));
        let rail = browser.bounds(cx, "library-rail").expect("the rail");
        assert!((f32::from(rail.size.width) - crate::library::RAIL_WIDTH).abs() < 0.5);
        assert!(browser.bounds(cx, "library-search").is_some());
        browser.click(cx, "library-rail-downloads");
        assert_eq!(section(&browser, cx), Section::Downloads);
        assert!(browser.bounds(cx, "library-empty").is_some());
        browser.click(cx, "library-rail-profiles");
        assert_eq!(section(&browser, cx), Section::Profiles);
        assert!(browser.bounds(cx, "library-search").is_none());
        assert!(browser.bounds(cx, "library-profile-card").is_some());
    }

    #[gpui::test]
    fn a_rail_label_stays_put_while_its_icon_bounces(cx: &mut TestAppContext) {
        let browser = Browser::open(cx);
        library_on(&browser, cx, true);
        open_library(&browser, cx);
        settle(&browser, cx);
        let at_rest = browser
            .bounds(cx, "library-rail-label-media")
            .expect("the label");
        browser.click(cx, "library-rail-media");
        assert!(
            crate::library::motion::kick_at(
                browser.window.as_str(),
                crate::library::rail::bounce_part(Section::Media),
                crate::sidebar::motion_clock::now(),
                crate::library::glyph::bounce_length(crate::library::glyph::MEDIA),
            )
            .is_some()
        );
        let bouncing = browser
            .bounds(cx, "library-rail-label-media")
            .expect("the label");
        assert_eq!(bouncing, at_rest);
    }

    #[gpui::test]
    fn the_library_button_opens_it_and_escape_closes_it(cx: &mut TestAppContext) {
        let browser = Browser::open(cx);
        library_on(&browser, cx, true);
        browser.click(cx, "library-button");
        settle(&browser, cx);
        assert!(crate::library::open(browser.window.as_str()));
        browser.keys(cx, "escape");
        settle(&browser, cx);
        assert!(!crate::library::open(browser.window.as_str()));
    }

    #[gpui::test]
    fn the_library_reports_showing_files_only_on_media_and_downloads(cx: &mut TestAppContext) {
        let browser = Browser::open(cx);
        let window = browser.window.as_str().to_owned();
        library_on(&browser, cx, true);
        assert!(!crate::library::shows_files(&window));
        open_library(&browser, cx);
        assert!(crate::library::shows_files(&window));
        browser.click(cx, "library-rail-history");
        browser.redraw(cx);
        assert!(!crate::library::shows_files(&window));
        browser.click(cx, "library-rail-downloads");
        browser.redraw(cx);
        assert!(crate::library::shows_files(&window));
        browser.keys(cx, "escape");
        settle(&browser, cx);
        assert!(!crate::library::shows_files(&window));
    }

    const FOLDER: &str = "/tmp/ardia-library-folder";

    fn staged_folder(browser: &Browser, status: crate::host::FolderStatus, files: usize) {
        let folder = std::path::Path::new(FOLDER);
        browser
            .host
            .set_downloads(Some(crate::host::DownloadSettings {
                folder: FOLDER.into(),
                ask_where_to_save: false,
                managed: false,
            }));
        let mut listing = crate::host::FolderListing::with_status(status);
        listing.files = (0..files)
            .map(|at| crate::host::FolderFile {
                path: folder.join(format!("{at}.png")),
                name: format!("{at}.png"),
                size: 1_000,
                added_ms: 1_000 + at as i64,
                modified_ms: 1_000 + at as i64,
                kind: crate::host::FileMediaKind::Image,
            })
            .collect();
        browser.host.stage_folder_media(folder, listing);
    }

    fn query(browser: &Browser, cx: &mut TestAppContext, text: &'static str) {
        browser
            .handle
            .update(cx, |view, window, cx| {
                view.handle(
                    crate::msg::Msg::Library(crate::library::model::LibraryMsg::Query(text.into())),
                    window,
                    cx,
                )
            })
            .expect("the window is open");
        browser.redraw(cx);
    }

    #[gpui::test]
    fn a_denied_folder_offers_its_fix_until_a_search_asks_for_something_else(
        cx: &mut TestAppContext,
    ) {
        let browser = Browser::open(cx);
        staged_folder(&browser, crate::host::FolderStatus::Denied, 3);
        library_on(&browser, cx, true);
        open_library(&browser, cx);
        assert_eq!(section(&browser, cx), Section::Media);
        assert!(browser.bounds(cx, "library-media-tile").is_none());
        assert!(browser.bounds(cx, "library-folder-fix").is_some());
        query(&browser, cx, "zebra");
        assert!(browser.bounds(cx, "library-empty").is_some());
        assert!(browser.bounds(cx, "library-folder-fix").is_none());
    }

    #[gpui::test]
    fn a_missing_folder_shows_its_fix_and_no_dead_tiles(cx: &mut TestAppContext) {
        let browser = Browser::open(cx);
        staged_folder(&browser, crate::host::FolderStatus::Missing, 3);
        library_on(&browser, cx, true);
        open_library(&browser, cx);
        assert!(browser.bounds(cx, "library-media-tile").is_none());
        assert!(browser.bounds(cx, "library-folder-fix").is_some());
    }

    #[gpui::test]
    fn an_unavailable_folder_says_so_without_a_button(cx: &mut TestAppContext) {
        let browser = Browser::open(cx);
        staged_folder(&browser, crate::host::FolderStatus::Unavailable, 0);
        library_on(&browser, cx, true);
        open_library(&browser, cx);
        assert!(browser.bounds(cx, "library-empty").is_some());
        assert!(browser.bounds(cx, "library-folder-fix").is_none());
    }

    #[gpui::test]
    fn an_empty_folder_says_no_media_and_offers_no_fix(cx: &mut TestAppContext) {
        let browser = Browser::open(cx);
        staged_folder(&browser, crate::host::FolderStatus::Ok, 0);
        library_on(&browser, cx, true);
        open_library(&browser, cx);
        assert!(crate::library::open(browser.window.as_str()));
        assert!(browser.bounds(cx, "library-empty").is_some());
        assert!(browser.bounds(cx, "library-media-tile").is_none());
        assert!(browser.bounds(cx, "library-folder-fix").is_none());
    }

    #[gpui::test]
    fn thousands_of_files_draw_only_the_tiles_on_screen(cx: &mut TestAppContext) {
        let browser = Browser::open(cx);
        let window = browser.window.as_str().to_owned();
        staged_folder(&browser, crate::host::FolderStatus::Ok, 5_000);
        library_on(&browser, cx, true);
        open_library(&browser, cx);
        let list = super::list_key(&window, Section::Media);
        let drawn = crate::primitives::virtual_list::visible_items(&list).len();
        assert!(browser.bounds(cx, "library-media-tile").is_some());
        assert!(drawn > 0 && drawn < 200, "{drawn} of 5000 tiles are drawn");
        query(&browser, cx, "4999.png");
        let last = super::slot_key(&crate::library::ItemKey::File(
            std::path::Path::new(FOLDER).join("4999.png"),
        ));
        assert_eq!(
            crate::primitives::virtual_list::visible_items(&list)
                .iter()
                .filter(|key| !key.starts_with("day:"))
                .cloned()
                .collect::<Vec<_>>(),
            vec![last],
            "a search finds the one file among thousands"
        );
    }

    fn vertical_scroll(
        browser: &Browser,
        cx: &mut TestAppContext,
        at: gpui::Point<gpui::Pixels>,
        dx: f32,
        dy: f32,
    ) {
        let event = |dx: f32, dy: f32, phase| gpui::ScrollEvent {
            position: at,
            delta: gpui::ScrollDelta::Pixels(gpui::point(gpui::px(dx), gpui::px(dy))),
            gesture_phase: phase,
            ..gpui::ScrollEvent::default()
        };
        let mut visual = gpui::VisualTestContext::from_window(browser.handle.into(), cx);
        visual.simulate_mouse_move(at, None, gpui::Modifiers::none());
        visual.simulate_event(event(0.0, 0.0, gpui::ScrollPhase::Began));
        for _ in 0..10 {
            visual.simulate_event(event(dx, dy, gpui::ScrollPhase::Changed));
        }
        visual.simulate_event(event(0.0, 0.0, gpui::ScrollPhase::Ended));
        visual.run_until_parked();
    }

    #[gpui::test]
    fn scrolling_the_grid_scrolls_it_and_leaves_the_library_open(cx: &mut TestAppContext) {
        let browser = Browser::open(cx);
        let window = browser.window.as_str().to_owned();
        staged_folder(&browser, crate::host::FolderStatus::Ok, 60);
        library_on(&browser, cx, true);
        open_library(&browser, cx);
        let panel = browser.bounds(cx, "library-panel").expect("the panel");
        let list = crate::primitives::virtual_list::owned_scroll_handle(
            super::list_key(&window, Section::Media),
            &window,
        );
        let before = list.offset().y;
        vertical_scroll(&browser, cx, panel.center(), 3.0, -40.0);
        settle(&browser, cx);
        assert!(crate::library::open(&window));
        assert!((crate::library::lead(&window, std::time::Instant::now()) - 1.0).abs() < 1e-3);
        assert!(list.offset().y < before, "the grid scrolled down");
    }

    struct TilePaint {
        fill: Option<gpui::Hsla>,
        outline: Option<gpui::Hsla>,
    }

    fn tile_paint(browser: &Browser, cx: &mut TestAppContext) -> TilePaint {
        let tile = browser.bounds(cx, "library-media-tile").expect("a tile");
        let (quads, scale) = browser
            .handle
            .update(cx, |_, window, _| {
                (window.painted_quads(), window.scale_factor())
            })
            .expect("open");
        let near =
            |a: gpui::ScaledPixels, b: gpui::Pixels| (a.0 - f32::from(b) * scale).abs() < 0.5;
        let at_tile: Vec<_> = quads
            .iter()
            .filter(|quad| {
                near(quad.bounds.origin.x, tile.origin.x)
                    && near(quad.bounds.origin.y, tile.origin.y)
                    && near(quad.bounds.size.width, tile.size.width)
                    && near(quad.bounds.size.height, tile.size.height)
            })
            .collect();
        TilePaint {
            fill: at_tile
                .iter()
                .filter_map(|quad| quad.background.as_solid())
                .find(|fill| fill.a > 0.0),
            outline: at_tile
                .iter()
                .find(|quad| quad.border_widths.left.0 > 0.0)
                .map(|quad| quad.border_color),
        }
    }

    #[gpui::test]
    fn the_view_toggle_turns_media_cards_into_rows_and_back(cx: &mut TestAppContext) {
        let browser = Browser::open(cx);
        staged_folder(&browser, crate::host::FolderStatus::Ok, 4);
        library_on(&browser, cx, true);
        open_library(&browser, cx);
        assert!(browser.bounds(cx, "library-media-tile").is_some());
        assert!(browser.bounds(cx, "library-media-row").is_none());
        let toggle = browser.bounds(cx, "library-view-toggle").expect("a toggle");
        let toggle_width = f32::from(toggle.size.width);
        assert_eq!(toggle_width, crate::library::views::button_box());
        let views = browser.state().settings.sidebar_library_views;
        browser.act(
            cx,
            Action::UpdateSettings {
                patch: SettingsPatch::new().set(
                    "sidebarLibraryViews",
                    crate::library::views::toggled(&views, Section::Media),
                ),
                from_sync: false,
            },
        );
        settle(&browser, cx);
        assert!(browser.bounds(cx, "library-media-row").is_some());
        assert!(browser.bounds(cx, "library-media-tile").is_none());
        assert!(browser.bounds(cx, "library-profile-filter").is_none());
    }

    #[gpui::test]
    fn a_themed_tile_paints_the_library_item_fill_and_outline(cx: &mut TestAppContext) {
        use crate::primitives::theme_bridge::hsla;
        use ardia_theme::RgbaColor;
        let theme = ardia_theme::theme_file::parse_theme_file(
            "t.json",
            r##"{"light":{"libraryItem":"#00001712","libraryItemOutline":"#00000008"},"dark":{"libraryItem":"#00001712","libraryItemOutline":"#00000008"}}"##,
        );
        assert!(theme.problems.is_empty(), "{:?}", theme.problems);
        let _themed = ardia_theme::theme_file::base_theme_here(theme.roles);
        let browser = Browser::open(cx);
        staged_folder(&browser, crate::host::FolderStatus::Ok, 4);
        library_on(&browser, cx, true);
        open_library(&browser, cx);
        let paint = tile_paint(&browser, cx);
        assert_eq!(paint.fill, Some(hsla(RgbaColor::hexa(0x00001712))));
        assert_eq!(paint.outline, Some(hsla(RgbaColor::hexa(0x00000008))));
    }

    #[gpui::test]
    fn with_no_theme_a_tile_rests_as_a_card_on_the_pinned_fill_and_hairline(
        cx: &mut TestAppContext,
    ) {
        let _none = ardia_theme::theme_file::base_theme_here(None);
        let browser = Browser::open(cx);
        staged_folder(&browser, crate::host::FolderStatus::Ok, 4);
        library_on(&browser, cx, true);
        open_library(&browser, cx);
        let paint = tile_paint(&browser, cx);
        let fill = paint.fill.expect("a resting card has the pinned fill");
        let outline = paint.outline.expect("and the pinned hairline");
        assert!(fill.a > 0.0 && outline.a > 0.0);
        assert_ne!(fill, outline);
    }

    fn width_of(browser: &Browser, cx: &mut TestAppContext, selector: &'static str) -> f32 {
        f32::from(browser.bounds(cx, selector).expect(selector).size.width)
    }

    fn lead_now(browser: &Browser) -> f32 {
        crate::library::lead(browser.window.as_str(), motion_clock::now())
    }

    #[gpui::test]
    fn reduce_motion_opens_and_closes_it_at_rest_on_the_first_frame(cx: &mut TestAppContext) {
        let browser = Browser::open(cx);
        library_on(&browser, cx, true);
        cx.update(|cx| cx.set_reduce_motion(true));
        motion_clock::step_by_hand();
        browser.click(cx, "library-button");
        browser.redraw(cx);
        let opened = lead_now(&browser);
        browser.keys(cx, "escape");
        browser.redraw(cx);
        let closed = lead_now(&browser);
        motion_clock::run_freely();
        cx.update(|cx| cx.set_reduce_motion(false));
        assert_eq!(opened, 1.0, "the library is fully open on its first frame");
        assert_eq!(closed, 0.0, "and fully shut on the frame after Escape");
    }

    #[gpui::test]
    fn a_trailing_sidebar_puts_the_rail_on_the_window_edge(cx: &mut TestAppContext) {
        let browser = Browser::open(cx);
        browser.act(
            cx,
            Action::UpdateSettings {
                patch: SettingsPatch::new().set("sidebarSide", "right"),
                from_sync: false,
            },
        );
        library_on(&browser, cx, true);
        open_library(&browser, cx);
        let rail = browser.bounds(cx, "library-rail").expect("the rail");
        let panel = browser.bounds(cx, "library-panel").expect("the panel");
        let window = browser
            .handle
            .update(cx, |_, window, _| window.viewport_size().width)
            .expect("the window is open");
        assert!(
            rail.origin.x > panel.origin.x,
            "the rail sits outside the panel"
        );
        assert!(
            (f32::from(window - (rail.origin.x + rail.size.width))).abs() < 0.5,
            "the rail meets the window's right edge"
        );
    }

    #[gpui::test]
    fn resizing_the_window_mid_morph_lands_on_the_new_room(cx: &mut TestAppContext) {
        let browser = Browser::open(cx);
        library_on(&browser, cx, true);
        settle(&browser, cx);
        let base = width_of(&browser, cx, "sidebar");
        motion_clock::step_by_hand();
        browser
            .handle
            .update(cx, |view, window, cx| {
                view.run_command("toggleLibrary", window, cx)
            })
            .expect("the window is open");
        for _ in 0..4 {
            motion_clock::advance(Duration::from_millis(16));
            browser.redraw(cx);
        }
        let mid = lead_now(&browser);
        let narrow = 700.0;
        let visual = gpui::VisualTestContext::from_window(browser.handle.into(), cx);
        let height = browser
            .handle
            .update(cx, |_, window, _| window.viewport_size().height)
            .expect("the window is open");
        visual.simulate_resize(gpui::size(gpui::px(narrow), height));
        for _ in 0..90 {
            motion_clock::advance(Duration::from_millis(16));
            browser.redraw(cx);
        }
        motion_clock::run_freely();
        assert!(mid > 0.0 && mid < 1.0, "caught mid-morph at {mid}");
        assert!((lead_now(&browser) - 1.0).abs() < 1e-3);
        let room = crate::library::room_width(Section::Media, 1, base, narrow);
        assert!(
            (width_of(&browser, cx, "sidebar") - room).abs() < 0.5,
            "the sidebar settles on the narrow window's room"
        );
    }

    #[gpui::test]
    fn profile_cards_line_their_badges_up_whichever_one_is_current(cx: &mut TestAppContext) {
        let browser = Browser::open(cx);
        browser.act(
            cx,
            ardia_state::Action::CreateProfile {
                name: "Work".into(),
                color: None,
                icon: None,
            },
        );
        library_on(&browser, cx, true);
        open_library(&browser, cx);
        browser.click(cx, "library-rail-profiles");
        browser.redraw(cx);
        let current = browser
            .bounds(cx, "library-profile-badge-current")
            .expect("the current profile's badge");
        let other = browser
            .bounds(cx, "library-profile-badge-other")
            .expect("the other profile's badge");
        assert_eq!(current.origin.y, other.origin.y);
    }

    fn second_profile(browser: &Browser, cx: &mut TestAppContext) -> ardia_state::ProfileId {
        browser.act(
            cx,
            Action::CreateProfile {
                name: "Work".into(),
                color: None,
                icon: None,
            },
        );
        let state = browser.state();
        state
            .profile_order
            .iter()
            .find(|id| state.profile(id.as_str()).is_some_and(|p| p.name == "Work"))
            .cloned()
            .expect("work")
    }

    fn all_profiles(browser: &Browser, cx: &mut TestAppContext, on: bool) {
        browser.act(
            cx,
            Action::UpdateSettings {
                patch: SettingsPatch::new().set("sidebarLibraryAllProfiles", on),
                from_sync: false,
            },
        );
    }

    fn list_view(browser: &Browser, cx: &mut TestAppContext, section: &str) {
        browser.act(
            cx,
            Action::UpdateSettings {
                patch: SettingsPatch::new().set(
                    "sidebarLibraryViews",
                    serde_json::json!({ section: "list" }),
                ),
                from_sync: false,
            },
        );
    }

    #[gpui::test]
    fn download_rows_carry_their_profiles_badge_only_when_every_profile_is_shown(
        cx: &mut TestAppContext,
    ) {
        let browser = Browser::open(cx);
        second_profile(&browser, cx);
        let mut saved = crate::library::items::sample_download("saved-1");
        saved.profile = Some(String::new());
        browser.act(
            cx,
            Action::UpsertDownload {
                download: Box::new(saved),
            },
        );
        library_on(&browser, cx, true);
        list_view(&browser, cx, "downloads");
        all_profiles(&browser, cx, false);
        open_library(&browser, cx);
        browser.click(cx, "library-rail-downloads");
        browser.redraw(cx);
        assert!(browser.bounds(cx, "library-owner-badge-row").is_none());
        all_profiles(&browser, cx, true);
        browser.redraw(cx);
        let badge = browser
            .bounds(cx, "library-owner-badge-row")
            .expect("the owner badge");
        assert!((f32::from(badge.size.width) - 14.0).abs() < 0.5);
    }

    #[gpui::test]
    fn a_profile_card_renames_in_place_and_saves_on_return(cx: &mut TestAppContext) {
        let browser = Browser::open(cx);
        second_profile(&browser, cx);
        library_on(&browser, cx, true);
        open_library(&browser, cx);
        browser.click(cx, "library-rail-profiles");
        browser.redraw(cx);
        assert!(browser.bounds(cx, "library-profile-rename").is_none());
        browser.keys(cx, "down");
        browser.redraw(cx);
        browser.keys(cx, "enter");
        browser.redraw(cx);
        assert!(browser.bounds(cx, "library-profile-rename").is_some());
        browser.keys(cx, "cmd-a");
        browser.typed(cx, "Office");
        browser.keys(cx, "enter");
        browser.redraw(cx);
        let state = browser.state();
        let names: Vec<String> = state
            .profile_order
            .iter()
            .filter_map(|id| state.profile(id.as_str()).map(|p| p.name.clone()))
            .collect();
        assert!(names.contains(&"Office".to_owned()), "{names:?}");
        assert_eq!(names.len(), 2);
        assert!(browser.bounds(cx, "library-profile-rename").is_none());
        browser.keys(cx, "enter");
        browser.redraw(cx);
        assert!(
            browser.bounds(cx, "library-profile-rename").is_some(),
            "the list keeps the keys after a rename"
        );
        browser.keys(cx, "escape");
        browser.redraw(cx);
    }

    fn delete_with(cx: &mut TestAppContext, answer: bool) -> usize {
        let browser = Browser::open_with(cx, |host| host.set_confirm_answer(answer));
        second_profile(&browser, cx);
        library_on(&browser, cx, true);
        open_library(&browser, cx);
        browser.click(cx, "library-rail-profiles");
        browser.redraw(cx);
        browser.keys(cx, "down");
        browser.redraw(cx);
        browser.keys(cx, "cmd-backspace");
        cx.run_until_parked();
        browser.redraw(cx);
        browser.state().profile_order.len()
    }

    #[gpui::test]
    fn command_backspace_deletes_the_profile_under_the_cursor_once_confirmed(
        cx: &mut TestAppContext,
    ) {
        assert_eq!(delete_with(cx, true), 1);
    }

    #[gpui::test]
    fn command_backspace_keeps_the_profile_when_the_question_is_cancelled(cx: &mut TestAppContext) {
        assert_eq!(delete_with(cx, false), 2);
    }

    #[gpui::test]
    fn the_card_badge_opens_the_icon_picker(cx: &mut TestAppContext) {
        let browser = Browser::open(cx);
        second_profile(&browser, cx);
        library_on(&browser, cx, true);
        open_library(&browser, cx);
        browser.click(cx, "library-rail-profiles");
        browser.redraw(cx);
        assert!(browser.bounds(cx, "library-profile-icon").is_some());
        browser.click(cx, "library-profile-icon");
        browser.redraw(cx);
        assert!(crate::library::open(browser.window.as_str()));
        let picker = browser
            .handle
            .read_with(cx, |view, app| {
                view.people.read(app).picker_view().is_some()
            })
            .expect("the window is open");
        assert!(picker);
    }

    fn address_in_sidebar(browser: &Browser, cx: &mut TestAppContext) {
        browser.act(
            cx,
            Action::UpdateSettings {
                patch: SettingsPatch::new().set("addressBar", "sidebar"),
                from_sync: false,
            },
        );
    }

    #[gpui::test]
    fn hovering_the_library_button_shows_the_four_newest_downloads_above_it(
        cx: &mut TestAppContext,
    ) {
        let browser = Browser::open(cx);
        address_in_sidebar(&browser, cx);
        for i in 0..5 {
            let mut download = crate::library::items::sample_download(&format!("file-{i}.pdf"));
            download.profile = Some(String::new());
            download.start_time = Some(1_000.0 + f64::from(i));
            browser.act(
                cx,
                Action::UpsertDownload {
                    download: Box::new(download),
                },
            );
        }
        library_on(&browser, cx, true);
        motion_clock::step_by_hand();
        let button = browser.bounds(cx, "library-button").expect("the button");
        let mut visual = gpui::VisualTestContext::from_window(browser.handle.into(), cx);
        visual.simulate_mouse_move(button.center(), None, gpui::Modifiers::none());
        visual.run_until_parked();
        browser.redraw(cx);
        assert!(browser.bounds(cx, "library-hover-preview").is_none());
        motion_clock::advance(Duration::from_millis(480));
        browser.redraw(cx);
        assert!(browser.bounds(cx, "library-hover-preview").is_none());
        motion_clock::advance(Duration::from_millis(20));
        browser.redraw(cx);
        motion_clock::advance(Duration::from_millis(300));
        browser.redraw(cx);
        let card = browser
            .bounds(cx, "library-hover-preview")
            .expect("the preview");
        let gap = f32::from(button.top() - card.bottom());
        assert!(
            (gap - crate::library::hover_preview::LIFT).abs() < 0.5,
            "{gap}"
        );
        let height = f32::from(card.size.height);
        assert!((height - (4.0 + 4.0 * 56.0)).abs() < 0.5, "{height}");
        assert!(browser.bounds(cx, "library-hover-row:file-4.pdf").is_some());
        assert!(browser.bounds(cx, "library-hover-row:file-1.pdf").is_some());
        assert!(browser.bounds(cx, "library-hover-row:file-0.pdf").is_none());

        let row = browser
            .bounds(cx, "library-hover-row:file-4.pdf")
            .expect("a row");
        visual.simulate_mouse_move(row.center(), None, gpui::Modifiers::none());
        visual.run_until_parked();
        motion_clock::advance(Duration::from_millis(400));
        browser.redraw(cx);
        assert!(browser.bounds(cx, "library-hover-preview").is_some());

        let away = gpui::point(card.right() + gpui::px(300.0), card.top());
        visual.simulate_mouse_move(away, None, gpui::Modifiers::none());
        visual.run_until_parked();
        motion_clock::advance(Duration::from_millis(150));
        browser.redraw(cx);
        assert!(browser.bounds(cx, "library-hover-preview").is_some());
        motion_clock::advance(Duration::from_millis(20));
        browser.redraw(cx);
        motion_clock::advance(Duration::from_millis(150));
        browser.redraw(cx);
        assert!(browser.bounds(cx, "library-hover-preview").is_none());
        motion_clock::run_freely();
    }

    #[gpui::test]
    fn the_preview_stays_away_while_the_library_is_open(cx: &mut TestAppContext) {
        let browser = Browser::open(cx);
        address_in_sidebar(&browser, cx);
        let mut download = crate::library::items::sample_download("only.pdf");
        download.profile = Some(String::new());
        browser.act(
            cx,
            Action::UpsertDownload {
                download: Box::new(download),
            },
        );
        library_on(&browser, cx, true);
        open_library(&browser, cx);
        motion_clock::step_by_hand();
        let button = browser.bounds(cx, "library-button").expect("the button");
        let mut visual = gpui::VisualTestContext::from_window(browser.handle.into(), cx);
        visual.simulate_mouse_move(button.center(), None, gpui::Modifiers::none());
        visual.run_until_parked();
        motion_clock::advance(Duration::from_millis(900));
        browser.redraw(cx);
        assert!(browser.bounds(cx, "library-hover-preview").is_none());
        motion_clock::run_freely();
    }

    fn cards_view(browser: &Browser, cx: &mut TestAppContext, section: &str) {
        browser.act(
            cx,
            Action::UpdateSettings {
                patch: SettingsPatch::new().set(
                    "sidebarLibraryViews",
                    serde_json::json!({ section: "cards" }),
                ),
                from_sync: false,
            },
        );
    }

    fn right_click(visual: &mut gpui::VisualTestContext, at: gpui::Point<gpui::Pixels>) {
        visual.simulate_event(gpui::MouseDownEvent {
            button: gpui::MouseButton::Right,
            position: at,
            modifiers: gpui::Modifiers::none(),
            click_count: 1,
            first_mouse: false,
        });
        visual.run_until_parked();
    }

    fn close_menu(browser: &Browser, cx: &mut TestAppContext) {
        browser
            .handle
            .update(cx, |view, window, cx| {
                view.handle(crate::msg::Msg::Menu(None), window, cx)
            })
            .expect("the window is open");
        browser.redraw(cx);
    }

    fn wait_for_card(browser: &Browser, cx: &mut TestAppContext) {
        cx.executor().advance_clock(Duration::from_millis(1200));
        browser.redraw(cx);
    }

    #[gpui::test]
    fn a_menu_on_a_download_card_hides_its_details_until_the_pointer_comes_back(
        cx: &mut TestAppContext,
    ) {
        let browser = Browser::open(cx);
        let mut saved = crate::library::items::sample_download("menu-card.pdf");
        saved.profile = Some(String::new());
        browser.act(
            cx,
            Action::UpsertDownload {
                download: Box::new(saved),
            },
        );
        library_on(&browser, cx, true);
        cards_view(&browser, cx, "downloads");
        open_library(&browser, cx);
        browser.click(cx, "library-rail-downloads");
        browser.redraw(cx);
        let card = browser.bounds(cx, "library-card").expect("a download card");
        let mut visual = gpui::VisualTestContext::from_window(browser.handle.into(), cx);
        visual.simulate_mouse_move(card.center(), None, gpui::Modifiers::none());
        visual.run_until_parked();
        wait_for_card(&browser, cx);
        assert!(
            browser.bounds(cx, "live-hover-card").is_some(),
            "details show on hover"
        );

        right_click(&mut visual, card.center());
        browser.redraw(cx);
        assert!(
            browser.bounds(cx, "live-hover-card").is_none(),
            "the menu takes the details away at once"
        );
        let nudge = card.center() + gpui::point(gpui::px(3.0), gpui::px(2.0));
        visual.simulate_mouse_move(nudge, None, gpui::Modifiers::none());
        visual.run_until_parked();
        wait_for_card(&browser, cx);
        assert!(
            browser.bounds(cx, "live-hover-card").is_none(),
            "none while the menu is up"
        );

        close_menu(&browser, cx);
        visual.simulate_mouse_move(card.center(), None, gpui::Modifiers::none());
        visual.run_until_parked();
        wait_for_card(&browser, cx);
        assert!(
            browser.bounds(cx, "live-hover-card").is_none(),
            "still on the card after the menu: no details"
        );

        let away = gpui::point(card.right() + gpui::px(200.0), card.center().y);
        visual.simulate_mouse_move(away, None, gpui::Modifiers::none());
        visual.run_until_parked();
        visual.simulate_mouse_move(card.center(), None, gpui::Modifiers::none());
        visual.run_until_parked();
        wait_for_card(&browser, cx);
        assert!(
            browser.bounds(cx, "live-hover-card").is_some(),
            "leaving and coming back shows the details again"
        );
    }

    #[gpui::test]
    fn voice_over_opening_the_menu_hides_the_details_too(cx: &mut TestAppContext) {
        let browser = Browser::open(cx);
        let mut saved = crate::library::items::sample_download("voice-card.pdf");
        saved.profile = Some(String::new());
        browser.act(
            cx,
            Action::UpsertDownload {
                download: Box::new(saved),
            },
        );
        library_on(&browser, cx, true);
        cards_view(&browser, cx, "downloads");
        open_library(&browser, cx);
        browser.click(cx, "library-rail-downloads");
        browser.redraw(cx);
        let card = browser.bounds(cx, "library-card").expect("a download card");
        let mut visual = gpui::VisualTestContext::from_window(browser.handle.into(), cx);
        visual.simulate_mouse_move(card.center(), None, gpui::Modifiers::none());
        visual.run_until_parked();
        wait_for_card(&browser, cx);
        assert!(browser.bounds(cx, "live-hover-card").is_some());
        let handle: gpui::AnyWindowHandle = browser.handle.into();
        handle
            .update(cx, |_, window, _| window.activate_a11y_for_tests())
            .expect("the window is open");
        browser.redraw(cx);
        let tree = handle
            .update(cx, |_, window, _| window.a11y_tree_for_tests())
            .expect("the window is open")
            .expect("an accessibility tree");
        let node = tree
            .nodes
            .iter()
            .find(|(_, data)| {
                data.label()
                    .is_some_and(|label| label.starts_with("voice-card.pdf"))
                    && data.supports_action(gpui::accesskit::Action::ShowContextMenu)
            })
            .map(|(node, _)| *node)
            .expect("the card offers Show Menu");
        handle
            .update(cx, |_, window, cx| {
                window.perform_a11y_action_for_tests(
                    node,
                    gpui::accesskit::Action::ShowContextMenu,
                    cx,
                )
            })
            .expect("the window is open");
        cx.run_until_parked();
        browser.redraw(cx);
        assert!(browser.bounds(cx, "live-hover-card").is_none());
    }

    #[gpui::test]
    fn a_menu_on_the_footer_box_hides_the_preview_until_the_pointer_comes_back(
        cx: &mut TestAppContext,
    ) {
        let browser = Browser::open(cx);
        address_in_sidebar(&browser, cx);
        let mut download = crate::library::items::sample_download("box.pdf");
        download.profile = Some(String::new());
        browser.act(
            cx,
            Action::UpsertDownload {
                download: Box::new(download),
            },
        );
        library_on(&browser, cx, true);
        motion_clock::step_by_hand();
        let button = browser.bounds(cx, "library-button").expect("the button");
        let mut visual = gpui::VisualTestContext::from_window(browser.handle.into(), cx);
        visual.simulate_mouse_move(button.center(), None, gpui::Modifiers::none());
        visual.run_until_parked();
        browser.redraw(cx);
        motion_clock::advance(Duration::from_millis(800));
        browser.redraw(cx);
        assert!(browser.bounds(cx, "library-hover-preview").is_some());

        right_click(&mut visual, button.center());
        browser.redraw(cx);
        assert!(browser.bounds(cx, "library-hover-preview").is_none());
        close_menu(&browser, cx);
        visual.simulate_mouse_move(
            button.center() + gpui::point(gpui::px(1.0), gpui::px(1.0)),
            None,
            gpui::Modifiers::none(),
        );
        visual.run_until_parked();
        motion_clock::advance(Duration::from_millis(800));
        browser.redraw(cx);
        assert!(browser.bounds(cx, "library-hover-preview").is_none());

        let away = gpui::point(
            button.right() + gpui::px(400.0),
            button.top() - gpui::px(300.0),
        );
        visual.simulate_mouse_move(away, None, gpui::Modifiers::none());
        visual.run_until_parked();
        visual.simulate_mouse_move(button.center(), None, gpui::Modifiers::none());
        visual.run_until_parked();
        browser.redraw(cx);
        motion_clock::advance(Duration::from_millis(800));
        browser.redraw(cx);
        assert!(browser.bounds(cx, "library-hover-preview").is_some());
        motion_clock::run_freely();
    }
}
