use super::*;

impl PeopleLayer {
    pub(super) fn name_input(
        &mut self,
        placeholder: &'static str,
        name: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> (Entity<TextInput>, Subscription) {
        let p = self.look(window).p;
        let creating = name.is_none();
        let input = cx.new(|cx| TextInput::new(placeholder, cx));
        input.update(cx, |input, cx| {
            input.set_style(crate::primitives::text_input::InputStyle::palette(&p), cx);
            if let Some(name) = name {
                input.set_text(name, true, cx);
            }
        });
        let subscription =
            cx.subscribe_in(
                &input,
                window,
                move |layer, _, event, window, cx| match event {
                    InputEvent::Submit(_) if creating => layer.submit_create(window, cx),
                    InputEvent::Submit(_) => layer.submit_rename(cx),
                    InputEvent::Cancel => layer.close(cx),
                    _ => {}
                },
            );
        self.remember_opener(window, cx);
        focus_input(&input, window, cx);
        (input, subscription)
    }

    pub(crate) fn open_create(
        &mut self,
        moving: Vec<ardia_state::TabId>,
        profile: Option<ProfileId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let state = self.host.store().snapshot();
        let (input, subscription) = self.name_input(create::name_prompt(&state), None, window, cx);
        let current = profile
            .or_else(|| {
                state
                    .windows
                    .get(&self.window_id)
                    .map(|w| w.profile_id.clone())
            })
            .unwrap_or_else(|| ProfileId::from(state.settings.default_profile_id.clone()));
        self.create = Some(CreateSheet {
            input,
            form: CreateForm {
                color: unused_profile_color(&state),
                share: state.settings.spaces_enabled,
                share_with: Some(current),
            },
            moving,
            _input: subscription,
        });
    }
}
