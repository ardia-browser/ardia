use futures::channel::oneshot;
use gpui::{App, Window};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Confirmation {
    pub title: String,
    pub message: String,
    pub confirm: String,
    pub destructive: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ConfirmationPrompt<'a> {
    pub level: gpui::PromptLevel,
    pub detail: Option<&'a str>,
    pub buttons: [gpui::PromptButton; 2],
}

pub fn confirmation_prompt<'a>(
    destructive: bool,
    message: &'a str,
    confirm: &str,
    cancel: &str,
) -> ConfirmationPrompt<'a> {
    ConfirmationPrompt {
        level: if destructive {
            gpui::PromptLevel::Critical
        } else {
            gpui::PromptLevel::Warning
        },
        detail: (!message.is_empty()).then_some(message),
        buttons: [
            gpui::PromptButton::ok(confirm.to_owned()),
            gpui::PromptButton::cancel(cancel.to_owned()),
        ],
    }
}

pub fn prompt_confirmation(
    window: &mut Window,
    cx: &mut App,
    question: &Confirmation,
) -> oneshot::Receiver<bool> {
    let shown = confirmation_prompt(
        question.destructive,
        &question.message,
        &question.confirm,
        "Cancel",
    );
    let choice = shown.show(window, cx, &question.title);
    let (answer, reply) = oneshot::channel();
    cx.foreground_executor()
        .spawn(async move {
            let _ = answer.send(choice.await.is_ok_and(|chosen| chosen == 0));
        })
        .detach();
    reply
}
