use gpui::{AnyElement, IntoElement, ParentElement, SharedString, Styled, div};
use state::downloads::downloads_on_close;
use state::tabs::Tab;
use theme::layout::panel;
use theme::tokens::popover_width;

use crate::i18n;
use crate::msg::Msg;
use crate::scale::px;
use crate::site::parts::{PromptBody, emit_click, pill, prompt_body, prompt_popover};
use crate::window::chrome::Chrome;
use crate::window::layout::Rect;

pub const WIDTH: f32 = popover_width::M;

pub fn request_id(tab: &Tab, index: usize) -> String {
    format!("{}#{index}", tab.id)
}

pub fn downloads_running(count: usize) -> SharedString {
    if count == 1 {
        SharedString::new_static(i18n::t("A download is still in progress"))
    } else {
        i18n::tf(
            "{count} downloads are still in progress",
            &[("count", &count.to_string())],
        )
        .into()
    }
}

fn downloads_warning(active: usize, cancelled: usize) -> (SharedString, Option<&'static str>) {
    let (count, message) = match (active, cancelled) {
        (_, 1) => (1, "Closing this window cancels it."),
        (_, 2..) => (cancelled, "Closing this window cancels them."),
        (0, 0) => return (i18n::t("Close this window?").into(), None),
        (1, 0) => (1, "It keeps downloading after you close this window."),
        _ => (active, "They keep downloading after you close this window."),
    };
    (downloads_running(count), Some(i18n::t(message)))
}

pub fn close_with_downloads(c: &Chrome, page: Rect) -> AnyElement {
    let counts = downloads_on_close(c.state, &c.window.id);
    let (title, message) = downloads_warning(counts.active, counts.cancelled);
    let body = prompt_body(
        c,
        PromptBody {
            icons: vec!["arrow.down.circle"],
            image: None,
            title,
            message: message.map(Into::into),
            detail: Vec::new(),
            buttons: vec![
                pill(
                    c,
                    "close-downloads-cancel",
                    "Keep Window",
                    false,
                    emit_click(c, vec![Msg::ConfirmClose(false)]),
                ),
                pill(
                    c,
                    "close-downloads-confirm",
                    "Close Window",
                    true,
                    emit_click(c, vec![Msg::ConfirmClose(true)]),
                ),
            ],
        },
    );
    let left = crate::window::overlay_stage::centred_left(c.layout, page, WIDTH);
    let edge =
        crate::window::caption_buttons::page_top_clear_of_corner(c.layout, left, WIDTH, page.y);
    div()
        .absolute()
        .left(px(left))
        .top(px(edge + panel::POPOVER_MARGIN))
        .child(prompt_popover(
            c,
            "close-downloads",
            WIDTH,
            body,
            Some(emit_click(c, vec![Msg::ConfirmClose(false)])),
        ))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::downloads_warning;

    #[test]
    fn the_download_warning_says_what_closing_really_does() {
        let words = |active, cancelled| {
            let (title, message) = downloads_warning(active, cancelled);
            format!("{title}: {}", message.unwrap())
        };
        assert_eq!(
            words(1, 0),
            "A download is still in progress: It keeps downloading after you close this window."
        );
        assert_eq!(downloads_warning(0, 0), ("Close this window?".into(), None));
        assert_eq!(
            words(3, 0),
            "3 downloads are still in progress: They keep downloading after you close this window."
        );
        assert_eq!(
            words(3, 1),
            "A download is still in progress: Closing this window cancels it."
        );
        assert_eq!(
            words(5, 2),
            "2 downloads are still in progress: Closing this window cancels them."
        );
    }

    #[test]
    fn the_download_warning_translates_the_count_and_outcome() {
        crate::i18n::with_locale(crate::i18n::Locale::SimplifiedChinese, || {
            let (title, message) = downloads_warning(3, 0);
            assert_eq!(title.as_ref(), "仍有 3 项下载正在进行");
            assert_eq!(message, Some("关闭此窗口后，这些下载仍会继续。"));
            assert_eq!(downloads_warning(2, 1).1, Some("关闭此窗口将取消此下载。"));
        });
    }
}
