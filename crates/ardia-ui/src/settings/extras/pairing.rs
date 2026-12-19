use super::*;

impl SettingsWindowView {
    pub(in crate::settings) fn refresh_pairing(&mut self, cx: &mut Context<Self>) {
        let shown = matches!(&self.sub.detail, Some(Detail::Extension(id)) if ONE_PASSWORD_EXTENSIONS.contains(&id.as_str()));
        if !shown {
            self.extras.pairing_probe = None;
            return;
        }
        if self.extras.pairing_probe.is_some() {
            return;
        }
        self.extras.pairing_probe = Some(cx.spawn(async move |this, cx| {
            let description = cx
                .background_executor()
                .spawn(async {
                    password_app_needs_pairing().then(|| {
                        pairing_steps_on(crate::platform_copy::PLATFORM, in_applications_folder())
                    })
                })
                .await;
            let _ = this.update(cx, |view, cx| {
                if view.extras.pairing_description != description {
                    view.extras.pairing_description = description;
                    cx.notify();
                }
            });
        }));
    }
}

pub fn pairing_rows(view: &SettingsWindowView, extension_id: &str) -> Vec<AnyElement> {
    use crate::platform_copy::{PLATFORM, Platform};
    let p = view.look.p;
    let Some(description) = view
        .extras
        .pairing_description
        .as_ref()
        .filter(|_| ONE_PASSWORD_EXTENSIONS.contains(&extension_id))
    else {
        return Vec::new();
    };
    let button = if PLATFORM == Platform::Linux {
        let command = linux_allow_command();
        let copied =
            view.extras.copied.as_ref().is_some_and(|(text, at)| {
                *text == command && motion_clock::since(*at) < COPIED_FOR
            });
        PushButton::new(
            "pairing-copy",
            if copied { "Copied" } else { "Copy Command" },
            &p,
        )
        .on_click(view.emit.click(cmd(format!("copy:{command}"))))
    } else {
        PushButton::new("pairing-open", "Open 1Password", &p)
            .on_click(view.emit.click(cmd(format!("openApp:{ONE_PASSWORD_APP}"))))
    };
    vec![
        section(&p, "Desktop app"),
        rows_group(
            &p,
            vec![tagged(
                "pairing".into(),
                row("pairing", &p)
                    .title(PAIRING_TITLE)
                    .description(description.clone())
                    .child(button),
            )],
        ),
    ]
}
