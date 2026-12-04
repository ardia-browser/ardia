use ardia_state::Action;
use ardia_state::settings::SettingsPatch;
use gpui::{TestAppContext, px};

use super::{answers, web_browser};
use crate::site::SiteAnswer;
use crate::site::model::{ExternalAppAsk, SitePage};

#[gpui::test]
fn external_app_remember_text_wraps_inside_its_prompt(cx: &mut TestAppContext) {
    let (browser, tab) = web_browser(cx);
    for (appearance, address_bar, label, wraps) in [
        ("light", "toolbar", "Always allow Zoom", false),
        (
            "light",
            "toolbar",
            "Always allow file:// to open links of this type in Visual Studio Code",
            true,
        ),
        (
            "dark",
            "sidebar",
            "Always allow file:// to open links of this type in Visual Studio Code",
            true,
        ),
    ] {
        browser.act(
            cx,
            Action::UpdateSettings {
                patch: SettingsPatch::new()
                    .set("appearance", appearance)
                    .set("addressBar", address_bar),
                from_sync: false,
            },
        );
        browser.host.set_site_page(
            tab.clone(),
            Some(SitePage {
                external_app: Some(ExternalAppAsk {
                    id: format!("{appearance}-{address_bar}-{wraps}"),
                    title: "Open Visual Studio Code?".into(),
                    message: Some("file:// wants to open this application.".into()),
                    remember: Some(label.into()),
                    ..ExternalAppAsk::default()
                }),
                ..SitePage::default()
            }),
        );
        browser.redraw(cx);
        let prompt = browser
            .bounds(cx, "site-external-app-prompt")
            .expect("the app-link prompt");
        let row = browser
            .bounds(cx, "external-app-remember")
            .expect("the remember row");
        let text = browser
            .bounds(cx, "external-app-remember-label")
            .expect("the remember label");
        let open = browser
            .bounds(cx, "external-app-open")
            .expect("the Open button");
        assert!(
            text.left() >= row.left() && text.right() <= row.right(),
            "the full label stays within its row: {text:?} in {row:?}"
        );
        assert!(
            text.right() < prompt.right(),
            "the label stays inside the prompt: {text:?} in {prompt:?}"
        );
        let line = crate::scale::px(crate::primitives::tokens::line_height::body());
        if wraps {
            assert!(
                text.size.height > line + px(1.),
                "the label wraps: {text:?}"
            );
        } else {
            assert!(
                text.size.height <= line + px(1.),
                "short copy stays on one line"
            );
        }
        assert!(
            text.bottom() < open.top(),
            "wrapped copy leaves room for Open"
        );
        browser.click(cx, "external-app-remember-label");
        browser.click(cx, "external-app-open");
        assert_eq!(
            answers(&browser).last(),
            Some(&SiteAnswer::ExternalApp {
                open: true,
                remember: true,
            }),
            "clicking the label still remembers the choice"
        );
    }
}
