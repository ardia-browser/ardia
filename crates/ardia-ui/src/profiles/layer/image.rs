use std::sync::Arc;

use ardia_state::ProfileId;
use gpui::{AnyElement, Context, IntoElement, ParentElement, Styled, Window, prelude::*};

use super::{PeopleLayer, PeopleMsg, Picker, ProfilePlace};
use crate::icon_picker::PickerAction;
use crate::icon_picker::{
    IconPickerEvent, IconPickerView, PickerSetup, Room, near_anchor, tokens as picker,
};
use crate::profiles::create::chosen_name;
use crate::profiles::{PROFILE_SYMBOLS, profile_badge};
use gpui::SharedString;

pub fn picker_actions(place: ProfilePlace, current: Option<&str>) -> Vec<PickerAction> {
    picker_actions_for(place, current, false)
}

fn picker_actions_for(
    place: ProfilePlace,
    current: Option<&str>,
    has_image: bool,
) -> Vec<PickerAction> {
    vec![
        PickerAction {
            title: SharedString::new_static("No Icon"),
            icon: Some(match place {
                ProfilePlace::Sidebar => "circle.fill",
                ProfilePlace::Settings => "textformat",
            }),
            primary: current.is_none() && !has_image,
            choice: None,
        },
        PickerAction {
            title: SharedString::new_static("Choose Image…"),
            icon: Some("photo"),
            primary: has_image,
            choice: None,
        },
    ]
}

impl PeopleLayer {
    pub(super) fn open_picker(
        &mut self,
        profile: ProfileId,
        place: ProfilePlace,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let state = self.host.store().snapshot();
        let Some(found) = state.profile(profile.as_str()) else {
            return;
        };
        let current = found.icon.clone();
        let has_image = found.icon_image.is_some();
        let p = self.look(window).p;
        let viewport = window.viewport_size();
        let room = Room {
            width: crate::scale::points(viewport.width),
            height: crate::scale::points(viewport.height),
        };
        let height = picker::height(true);
        let place_at = near_anchor(self.anchor.take(), height, room);
        let actions = picker_actions_for(place, current.as_deref(), has_image);
        let host = Arc::clone(&self.host);
        let view = cx.new(|cx| {
            IconPickerView::new(
                host,
                PickerSetup {
                    current,
                    symbols: PROFILE_SYMBOLS,
                    actions,
                    place: place_at,
                    p,
                },
                window,
                cx,
            )
        });
        let chosen_for = profile.clone();
        let events = cx.subscribe_in(
            &view,
            window,
            move |layer, _, event, window, cx| match event {
                IconPickerEvent::Choose(icon) => layer.choose_icon(&chosen_for, icon.clone(), cx),
                IconPickerEvent::PickImage => {
                    layer.picker = None;
                    layer.pick_profile_image(chosen_for.clone(), window, cx);
                }
                IconPickerEvent::Close => {
                    layer.picker = None;
                    cx.notify();
                }
            },
        );
        self.picker = Some(Picker {
            profile,
            live_folder: None,
            create: false,
            view,
            _events: events,
        });
    }

    pub(super) fn open_create_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(sheet) = self.create.as_ref() else {
            return;
        };
        let current = sheet.form.icon.clone();
        let has_image = sheet.form.icon_image.is_some();
        let p = self.look(window).p;
        let viewport = window.viewport_size();
        let room = Room {
            width: crate::scale::points(viewport.width),
            height: crate::scale::points(viewport.height),
        };
        let height = picker::height(true);
        let place_at = near_anchor(None, height, room);
        let actions = picker_actions_for(ProfilePlace::Settings, current.as_deref(), has_image);
        let host = Arc::clone(&self.host);
        let view = cx.new(|cx| {
            IconPickerView::new(
                host,
                PickerSetup {
                    current,
                    symbols: PROFILE_SYMBOLS,
                    actions,
                    place: place_at,
                    p,
                },
                window,
                cx,
            )
        });
        let events = cx.subscribe_in(
            &view,
            window,
            move |layer, _, event, window, cx| match event {
                IconPickerEvent::Choose(icon) => {
                    layer.choose_icon(&ProfileId::default_profile(), icon.clone(), cx)
                }
                IconPickerEvent::PickImage => {
                    layer.picker = None;
                    layer.pick_create_image(window, cx);
                }
                IconPickerEvent::Close => {
                    layer.picker = None;
                    cx.notify();
                }
            },
        );
        self.picker = Some(Picker {
            profile: ProfileId::default_profile(),
            live_folder: None,
            create: true,
            view,
            _events: events,
        });
    }

    pub(super) fn pick_profile_image(
        &mut self,
        profile: ProfileId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let paths = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Choose Image".into()),
        });
        let host = Arc::clone(&self.host);
        let window_id = self.window_id.clone();
        cx.spawn_in(window, async move |_, _| {
            let Some(path) = crate::file_prompt::chosen_path(paths, "profile image").await else {
                return;
            };
            if let Err(problem) =
                crate::profiles::icon_image::apply_path(host.as_ref(), &profile, &path)
            {
                crate::profiles::icon_image::toast_problem(host.as_ref(), window_id, problem);
            }
        })
        .detach();
    }

    fn pick_create_image(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Choose Image".into()),
        });
        let host = Arc::clone(&self.host);
        let window_id = self.window_id.clone();
        cx.spawn_in(window, async move |layer, cx| {
            let Some(path) = crate::file_prompt::chosen_path(paths, "profile image").await else {
                return;
            };
            match crate::profiles::icon_image::process_path(&path) {
                Ok(payload) => {
                    let _ = layer.update(cx, |layer, cx| {
                        if let Some(sheet) = layer.create.as_mut() {
                            sheet.form.icon_image = Some(payload);
                        }
                        cx.notify();
                    });
                }
                Err(problem) => {
                    crate::profiles::icon_image::toast_problem(host.as_ref(), window_id, problem);
                }
            }
        })
        .detach();
    }

    pub(super) fn drop_profile_image(
        &mut self,
        profile: &ProfileId,
        path: &std::path::Path,
        cx: &mut Context<Self>,
    ) {
        if let Err(problem) =
            crate::profiles::icon_image::apply_path(self.host.as_ref(), profile, path)
        {
            crate::profiles::icon_image::toast_problem(
                self.host.as_ref(),
                self.window_id.clone(),
                problem,
            );
        }
        cx.notify();
    }

    fn drop_create_image(&mut self, path: &std::path::Path, cx: &mut Context<Self>) {
        match crate::profiles::icon_image::process_path(path) {
            Ok(payload) => {
                if let Some(sheet) = self.create.as_mut() {
                    sheet.form.icon_image = Some(payload);
                }
            }
            Err(problem) => crate::profiles::icon_image::toast_problem(
                self.host.as_ref(),
                self.window_id.clone(),
                problem,
            ),
        }
        cx.notify();
    }
}

pub(super) fn create_icon(
    layer: &PeopleLayer,
    sheet: &super::CreateSheet,
    cx: &mut Context<PeopleLayer>,
) -> AnyElement {
    let typed = sheet.input.read(cx).text().to_owned();
    let state = layer.host.store().snapshot();
    let name = chosen_name(&typed, state.profile_order.len());
    let mut preview = ardia_state::profiles::Profile::new(
        ProfileId::default_profile(),
        name,
        sheet.form.color,
        Default::default(),
    );
    preview.icon = sheet.form.icon.clone();
    preview.icon_image = sheet.form.icon_image.clone();
    crate::primitives::controls::PushButton::surface(
        "create-profile-icon",
        "Change Icon",
        cx.listener(|layer, _, window, cx| {
            layer.handle(PeopleMsg::OpenCreateIconPicker, window, cx);
        }),
    )
    .debug_selector(|| "create-profile-icon".into())
    .cursor_pointer()
    .on_drop(
        cx.listener(move |layer, paths: &gpui::ExternalPaths, _, cx| {
            if let Some(path) = paths.paths().first() {
                layer.drop_create_image(path, cx);
            }
        }),
    )
    .child(profile_badge(layer.host.as_ref(), &preview, 48.0))
    .into_any_element()
}
