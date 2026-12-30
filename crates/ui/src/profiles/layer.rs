use std::sync::Arc;

use gpui::{
    AnyElement, Context, Entity, IntoElement, MouseButton, ParentElement, Render, SharedString,
    Styled, Subscription, Window, deferred, div, prelude::*,
};
use state::live::LiveCommand;
use state::{Action, ProfileId, WindowId};
use theme::ProfileColor;
use theme::tokens::{space, swatch};

use crate::host::UiHost;
use crate::icon_picker::{
    Anchor, IconPickerEvent, IconPickerView, PickerAction, PickerSetup, Room, near_anchor,
    tokens as picker,
};
use crate::look::{Look, Palette};
use crate::primitives::controls::{
    ButtonKind, PushButton, RadioLook, Toggle, profile_swatch, radio, text_field,
};
use crate::primitives::list::{ListRow, Row, group_frame};
use crate::primitives::sheets::{dialog_actions, dialog_title};
use crate::primitives::text_input::{InputEvent, TextInput, focus_input};
use crate::primitives::tokens::SheetSize;
use crate::profiles::create::{
    self, CreateForm, SUBTITLE, TITLE, chosen_name, selected_group, share_description, share_title,
};
use crate::profiles::{
    PROFILE_SYMBOLS, create_profile, rename_action, tokens, unused_profile_color, update_profile,
};
use crate::scale::px;
use crate::sidebar::icon_picker as folder_icons;

mod filter;
mod names;

use filter::FilterSheet;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProfilePlace {
    Sidebar,
    Settings,
}

#[derive(Clone, Debug, PartialEq)]
pub enum PeopleMsg {
    CreateProfile,
    CreateProfileMovingTabs(Vec<state::TabId>),
    Rename(ProfileId),
    OpenIconPicker {
        profile: ProfileId,
        place: ProfilePlace,
    },
    AnchorAt(Option<Anchor>),
    RenameLiveFolder(String),
    FilterLiveFolder(String),
    OpenLiveIconPicker(String),
}

struct CreateSheet {
    input: Entity<TextInput>,
    form: CreateForm,
    moving: Vec<state::TabId>,
    _input: Subscription,
}

enum EditTarget {
    Profile(ProfileId),
    LiveFolder(String),
}

impl EditTarget {
    fn profile(&self) -> Option<&ProfileId> {
        match self {
            Self::Profile(id) => Some(id),
            Self::LiveFolder(_) => None,
        }
    }
}

struct RenameSheet {
    target: EditTarget,
    input: Entity<TextInput>,
    _input: Subscription,
}

struct Picker {
    target: EditTarget,
    view: Entity<IconPickerView>,
    _events: Subscription,
}

pub struct PeopleLayer {
    host: Arc<dyn UiHost>,
    window_id: WindowId,
    anchor: Option<Anchor>,
    create: Option<CreateSheet>,
    rename: Option<RenameSheet>,
    filter: Option<FilterSheet>,
    picker: Option<Picker>,
    opener: Option<gpui::FocusHandle>,
}

pub fn picker_actions(place: ProfilePlace, current: Option<&str>) -> Vec<PickerAction> {
    vec![PickerAction {
        title: SharedString::new_static("No Icon"),
        icon: Some(match place {
            ProfilePlace::Sidebar => "circle.fill",
            ProfilePlace::Settings => "textformat",
        }),
        primary: current.is_none(),
        choice: None,
    }]
}

impl PeopleLayer {
    pub fn new(host: Arc<dyn UiHost>, window_id: WindowId) -> Self {
        PeopleLayer {
            host,
            window_id,
            anchor: None,
            create: None,
            rename: None,
            filter: None,
            picker: None,
            opener: None,
        }
    }

    fn remember_opener(&mut self, window: &Window, cx: &gpui::App) {
        if self.opener.is_none() {
            self.opener = window
                .focused(cx)
                .filter(|focused| focused.is_rendered(window));
        }
    }

    pub fn is_open(&self) -> bool {
        self.create.is_some()
            || self.rename.is_some()
            || self.filter.is_some()
            || self.picker.is_some()
    }

    pub fn creating(&self) -> bool {
        self.create.is_some()
    }

    pub fn renaming(&self) -> Option<&ProfileId> {
        self.rename.as_ref()?.target.profile()
    }

    #[cfg(test)]
    pub(crate) fn active_input(&self) -> Option<&Entity<TextInput>> {
        self.create
            .as_ref()
            .map(|sheet| &sheet.input)
            .or_else(|| self.rename.as_ref().map(|sheet| &sheet.input))
            .or_else(|| self.filter.as_ref().map(|sheet| &sheet.input))
    }

    pub fn picking_for(&self) -> Option<&ProfileId> {
        self.picker.as_ref()?.target.profile()
    }

    fn look(&self, window: &Window) -> Look {
        let state = self.host.store().snapshot();
        Look::new(&state, self.window_id.as_str(), window.appearance())
    }

    pub fn handle(&mut self, msg: PeopleMsg, window: &mut Window, cx: &mut Context<Self>) {
        match msg {
            PeopleMsg::CreateProfile => self.open_create(Vec::new(), None, window, cx),
            PeopleMsg::CreateProfileMovingTabs(tabs) => self.open_create(tabs, None, window, cx),
            PeopleMsg::Rename(profile) => {
                self.open_rename(EditTarget::Profile(profile), window, cx)
            }
            PeopleMsg::OpenIconPicker { profile, place } => {
                self.open_picker(EditTarget::Profile(profile), place, window, cx)
            }
            PeopleMsg::AnchorAt(anchor) => self.anchor = anchor,
            PeopleMsg::RenameLiveFolder(folder) => {
                self.open_rename(EditTarget::LiveFolder(folder), window, cx)
            }
            PeopleMsg::FilterLiveFolder(folder) => self.open_live_filter(folder, window, cx),
            PeopleMsg::OpenLiveIconPicker(folder) => self.open_picker(
                EditTarget::LiveFolder(folder),
                ProfilePlace::Sidebar,
                window,
                cx,
            ),
        }
        cx.notify();
    }

    pub fn close(&mut self, cx: &mut Context<Self>) {
        self.create = None;
        self.rename = None;
        self.filter = None;
        self.picker = None;
        cx.notify();
    }

    pub fn set_share(&mut self, on: bool, cx: &mut Context<Self>) {
        if let Some(sheet) = self.create.as_mut() {
            sheet.form.share = on;
            cx.notify();
        }
    }

    fn submit_create(&mut self, cx: &mut Context<Self>) {
        let Some(sheet) = self.create.take() else {
            return;
        };
        let state = self.host.store().snapshot();
        let name = chosen_name(sheet.input.read(cx).text(), &state);
        let groups = super::data_groups(&state);
        let group = selected_group(&groups, sheet.form.share_with.as_ref());
        if sheet.form.share && group.is_none() {
            cx.notify();
            return;
        }
        let owner = group
            .filter(|_| sheet.form.share && state.settings.spaces_enabled)
            .map(|g| g.data_id.clone());
        if let Some(created) = create_profile(&*self.host, name, Some(sheet.form.color), owner) {
            if sheet.form.share
                && !state.settings.spaces_enabled
                && let Some(with) = group.and_then(|g| g.profile_ids.first())
            {
                self.host.dispatch(Action::ShareProfileData {
                    profile: created.clone(),
                    with: with.clone(),
                });
            }
            if !sheet.moving.is_empty() {
                self.host.dispatch(Action::MoveTabsToProfile {
                    tabs: sheet.moving,
                    profile: created,
                    before: None,
                    background: false,
                });
            } else if state.window(self.window_id.as_str()).is_some() {
                self.host.dispatch(Action::SwitchProfile {
                    window: self.window_id.clone(),
                    profile: created,
                });
            }
        }
        cx.notify();
    }

    fn open_rename(&mut self, target: EditTarget, window: &mut Window, cx: &mut Context<Self>) {
        let (prompt, name) = match &target {
            EditTarget::Profile(id) => {
                let state = self.host.store().snapshot();
                let Some(profile) = state.profiles.get(id) else {
                    return;
                };
                (create::name_prompt(&state), profile.name.clone())
            }
            EditTarget::LiveFolder(id) => {
                let Some(live) = self.host.live() else {
                    return;
                };
                let Some(folder) = live.folders.get(id) else {
                    return;
                };
                ("Live folder name", folder.name.clone())
            }
        };
        let (input, subscription) = self.name_input(prompt, Some(name), window, cx);
        self.rename = Some(RenameSheet {
            target,
            input,
            _input: subscription,
        });
    }

    pub fn submit_rename(&mut self, cx: &mut Context<Self>) {
        let Some(sheet) = self.rename.take() else {
            return;
        };
        cx.notify();
        let name = sheet.input.read(cx).text().trim().to_owned();
        if name.is_empty() {
            return;
        }
        match sheet.target {
            EditTarget::LiveFolder(folder) => {
                self.host.live_command(LiveCommand::Rename { folder, name })
            }
            EditTarget::Profile(id) => {
                let state = self.host.store().snapshot();
                if state.profiles.get(&id).is_some_and(|p| p.name != name) {
                    self.host.dispatch(rename_action(id, name));
                }
            }
        }
    }

    fn open_picker(
        &mut self,
        target: EditTarget,
        place: ProfilePlace,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (current, symbols, actions) = match &target {
            EditTarget::Profile(id) => {
                let state = self.host.store().snapshot();
                let Some(profile) = state.profiles.get(id) else {
                    return;
                };
                let actions = picker_actions(place, profile.icon.as_deref());
                (profile.icon.clone(), PROFILE_SYMBOLS, actions)
            }
            EditTarget::LiveFolder(id) => {
                let Some(live) = self.host.live() else {
                    return;
                };
                let Some(folder) = live.folders.get(id) else {
                    return;
                };
                let actions = folder_icons::actions(false, folder.icon.as_deref());
                (folder.icon.clone(), folder_icons::SIDEBAR_SYMBOLS, actions)
            }
        };
        let viewport = window.viewport_size();
        let room = Room {
            width: crate::scale::points(viewport.width),
            height: crate::scale::points(viewport.height),
        };
        let height = picker::height(!actions.is_empty());
        let setup = PickerSetup {
            current,
            symbols,
            actions,
            place: near_anchor(self.anchor.take(), height, room),
            p: self.look(window).p,
        };
        let view = cx.new(|cx| IconPickerView::new(self.host.clone(), setup, window, cx));
        let events = cx.subscribe(&view, |layer, _, event, cx| {
            if let Some(picker) = layer.picker.take()
                && let IconPickerEvent::Choose(icon) = event
            {
                let icon = icon.clone();
                match picker.target {
                    EditTarget::Profile(id) => layer
                        .host
                        .dispatch(update_profile(id, |p| p.icon = Some(icon))),
                    EditTarget::LiveFolder(folder) => layer
                        .host
                        .live_command(LiveCommand::SetIcon { folder, icon }),
                }
            }
            cx.notify();
        });
        self.picker = Some(Picker {
            target,
            view,
            _events: events,
        });
    }

    fn render_create(
        &self,
        sheet: &CreateSheet,
        p: &Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let state = self.host.store().snapshot();
        let groups = super::data_groups(&state);
        let spaces = state.settings.spaces_enabled;
        let single = groups.len() == 1;
        let form = sheet.form.clone();
        let selected = selected_group(&groups, form.share_with.as_ref()).map(|g| g.data_id.clone());
        let swatches = div().flex().flex_wrap().gap(px(swatch::GAP)).children(
            ProfileColor::ALL.into_iter().map(|color| {
                let id = format!("create-color:{}", color.key());
                profile_swatch(id, color, form.color == color)
                    .debug_selector(move || format!("create-color:{}", color.key()))
                    .on_click(cx.listener(move |layer, _, _, cx| {
                        if let Some(sheet) = layer.create.as_mut() {
                            sheet.form.color = color;
                            cx.notify();
                        }
                    }))
            }),
        );
        let toggle = Toggle::new("create-share", form.share, p)
            .label(share_title(single))
            .on_toggle(cx.processor(|layer, on, _, cx| {
                if let Some(sheet) = layer.create.as_mut() {
                    sheet.form.share = on;
                    cx.notify();
                }
            }));
        let share_row = Row::new("create-share-row", p)
            .title(share_title(single))
            .when(form.share, |row| row.description(share_description(single)))
            .child(toggle);
        let group_list = (spaces || (form.share && !single)).then(|| {
            div()
                .flex()
                .flex_col()
                .px(px(space::XS))
                .pb(px(space::XS))
                .children(groups.iter().map(|group| {
                    let first = Some(ProfileId::new(&group.data_id));
                    let on = form.share && selected.as_deref() == Some(group.data_id.as_str());
                    let label = create::group_label(&state, group);
                    ListRow::new(
                        SharedString::from(format!("create-share:{}", group.data_id)),
                        p,
                    )
                    .label(label.clone())
                    .selected(on)
                    .height(tokens::SHARE_ROW_HEIGHT)
                    .on_click(cx.listener(move |layer, _, _, cx| {
                        if let Some(sheet) = layer.create.as_mut() {
                            sheet.form.share = true;
                            sheet.form.share_with = first.clone();
                            cx.notify();
                        }
                    }))
                    .child(radio(on, RadioLook::Compact, p))
                    .child(create::color_stack(
                        &create::group_swatches(&state, group),
                        p.dark,
                        create::STACK_DOT,
                    ))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(px(crate::primitives::tokens::type_size::body()))
                            .text_color(p.text)
                            .child(label),
                    )
                }))
                .when(spaces, |list| {
                    list.child(
                        ListRow::new("space-new-profile", p)
                            .label(crate::i18n::t("New Profile"))
                            .selected(!form.share)
                            .height(tokens::SHARE_ROW_HEIGHT)
                            .on_click(cx.listener(|layer, _, _, cx| layer.set_share(false, cx)))
                            .child(radio(!form.share, RadioLook::Compact, p))
                            .child(crate::i18n::t("New Profile")),
                    )
                })
        });
        let group = group_frame(p, true, true)
            .when(!spaces, |group| group.child(share_row))
            .children(group_list);
        sheet_frame(
            "create-profile",
            p,
            cx,
            vec![
                div()
                    .flex()
                    .flex_col()
                    .gap(px(space::XL))
                    .child(dialog_title(if spaces {crate::i18n::t("Create a Space")} else {TITLE}, Some(if spaces {crate::i18n::t("Choose a profile for this Space. A new profile starts with separate logins.")} else {SUBTITLE}.into()), None, p))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(space::L))
                            .child(text_field(&sheet.input, p, false))
                            .child(swatches),
                    )
                    .child(group)
                    .into_any_element(),
                actions(
                    p,
                    ("create-cancel", "Cancel"),
                    ("create-confirm", if spaces {"Create Space"} else {"Create Profile"}),
                    cx.listener(|layer, _, _, cx| layer.close(cx)),
                    cx.listener(|layer, _, _, cx| layer.submit_create(cx)),
                ),
            ],
        )
    }

    fn render_rename(
        &self,
        sheet: &RenameSheet,
        p: &Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        sheet_frame(
            "rename-profile",
            p,
            cx,
            vec![
                div()
                    .flex()
                    .flex_col()
                    .gap(px(space::L))
                    .child(dialog_title(
                        if matches!(sheet.target, EditTarget::LiveFolder(_)) {
                            "Rename Live Folder"
                        } else if self.host.store().snapshot().settings.spaces_enabled {
                            "Rename Space"
                        } else {
                            "Rename Profile"
                        },
                        None,
                        None,
                        p,
                    ))
                    .child(text_field(&sheet.input, p, false))
                    .into_any_element(),
                actions(
                    p,
                    ("rename-cancel", "Cancel"),
                    ("rename-confirm", "Rename"),
                    cx.listener(|layer, _, _, cx| layer.close(cx)),
                    cx.listener(|layer, _, _, cx| layer.submit_rename(cx)),
                ),
            ],
        )
    }
}

fn actions(
    p: &Palette,
    cancel: (&'static str, &'static str),
    confirm: (&'static str, &'static str),
    on_cancel: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
    on_confirm: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> AnyElement {
    dialog_actions(
        None,
        None,
        [
            PushButton::new(cancel.0, cancel.1, p)
                .on_click(on_cancel)
                .into_any_element(),
            PushButton::new(confirm.0, confirm.1, p)
                .kind(ButtonKind::Primary)
                .on_click(on_confirm)
                .into_any_element(),
        ],
        p,
    )
    .into_any_element()
}

fn sheet_frame(
    id: &'static str,
    p: &Palette,
    cx: &mut Context<PeopleLayer>,
    body: Vec<AnyElement>,
) -> AnyElement {
    let layer = cx.entity().downgrade();
    crate::primitives::sheets::Dialog::sheet(
        SharedString::from(format!("{id}-sheet")),
        SheetSize::S,
        p,
    )
    .selector(id)
    .on_dismiss(move |_, cx| {
        let _ = layer.update(cx, |layer, cx| layer.close(cx));
    })
    .children(body)
    .into_any_element()
}

impl Render for PeopleLayer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.is_open() {
            if let Some(opener) = self.opener.take() {
                window.defer(cx, move |window, cx| {
                    let lost = window
                        .focused(cx)
                        .is_none_or(|focused| !focused.is_rendered(window));
                    if lost && opener.is_rendered(window) {
                        window.focus(&opener, cx);
                    }
                });
            }
            return div().into_any_element();
        }
        let state = self.host.store().snapshot();
        let missing = |id: &ProfileId| !state.profiles.contains_key(id);
        if self.picking_for().is_some_and(missing) {
            self.picker = None;
        }
        if self.renaming().is_some_and(missing) {
            self.rename = None;
        }
        let p = self.look(window).p;
        if let Some(sheet) = &self.create {
            sheet.input.update(cx, |input, cx| {
                input.set_style(crate::primitives::text_input::InputStyle::palette(&p), cx)
            });
        }
        if let Some(sheet) = &self.rename {
            sheet.input.update(cx, |input, cx| {
                input.set_style(crate::primitives::text_input::InputStyle::palette(&p), cx)
            });
        }
        if let Some(picker) = &self.picker {
            picker.view.update(cx, |view, cx| view.set_palette(p, cx));
        }
        let create = self
            .create
            .as_ref()
            .map(|sheet| self.render_create(sheet, &p, cx));
        let rename = self
            .rename
            .as_ref()
            .map(|sheet| self.render_rename(sheet, &p, cx));
        let filter = self.render_filter(&p, cx);
        let picker = self.picker.as_ref().map(|picker| {
            div()
                .id("icon-picker-layer")
                .absolute()
                .inset_0()
                .occlude()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|layer, _, _, cx| {
                        layer.picker = None;
                        cx.notify();
                    }),
                )
                .child(picker.view.clone())
        });
        deferred(
            div()
                .id("people-layer")
                .absolute()
                .inset_0()
                .children(create)
                .children(rename)
                .children(filter)
                .children(picker),
        )
        .with_priority(crate::window::overlay_layers::MODAL_PRIORITY)
        .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_icon_action_matches_place() {
        let sidebar = picker_actions(ProfilePlace::Sidebar, None);
        assert_eq!(sidebar[0].icon, Some("circle.fill"));
        assert!(sidebar[0].primary);
        let settings = picker_actions(ProfilePlace::Settings, Some("🏠"));
        assert_eq!(settings[0].icon, Some("textformat"));
        assert!(!settings[0].primary);
        assert_eq!(settings[0].choice, None);
    }
}
