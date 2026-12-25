use super::editor::NOT_CONFIRMED;
use super::{Sheet, call_from_editor, field_text};
use crate::settings::SettingsWindowView;
use crate::settings::data::{self, Secret, SettingsCall};
use gpui::Context;
use state::ProfileId;

pub(super) fn digits_of(text: &str) -> String {
    text.chars().filter(char::is_ascii_digit).collect()
}

pub(super) fn save_password(view: &mut SettingsWindowView, cx: &mut Context<SettingsWindowView>) {
    let typed = |view: &SettingsWindowView, cx: &Context<SettingsWindowView>| {
        (field_text(view, 0, cx), Secret(field_text(view, 1, cx)))
    };
    let (username, password) = typed(view, cx);
    let Some(Sheet::Password {
        profile,
        saved,
        editing: true,
        busy: busy @ false,
        error,
        ..
    }) = view.sub.sheet.as_mut()
    else {
        return;
    };
    if password.0.is_empty() {
        return;
    }
    *busy = true;
    *error = None;
    let update = SettingsCall::UpdatePassword {
        profile: profile.clone(),
        origin: saved.origin.clone(),
        username: saved.username.clone(),
        new_username: (username != saved.username).then(|| username.clone()),
        password: password.clone(),
    };
    call_from_editor(view, update, cx, move |view, result, cx| {
        let sent = (username, password);
        if result.is_ok() && typed(view, cx) == sent {
            return close(view);
        }
        let Some(Sheet::Password {
            saved,
            revealed,
            busy,
            error,
            ..
        }) = view.sub.sheet.as_mut()
        else {
            return;
        };
        *busy = false;
        if result.is_err() {
            *error = Some(crate::i18n::t(NOT_CONFIRMED).to_owned());
            return;
        }
        let (username, password) = sent;
        saved.username = username;
        *revealed = Some(password.0);
        view.sub.reveal_ticket += 1;
    });
    cx.notify();
}

#[derive(PartialEq)]
struct TypedCard {
    number: Option<Secret>,
    name: String,
    month: Option<u32>,
    year: Option<i32>,
}

fn typed_card(view: &SettingsWindowView, cx: &Context<SettingsWindowView>) -> Option<TypedCard> {
    let Some(Sheet::Card {
        saved,
        shown_number,
        month,
        year,
        ..
    }) = &view.sub.sheet
    else {
        return None;
    };
    let number_field = saved.is_none() || shown_number.is_some();
    Some(TypedCard {
        number: number_field.then(|| Secret(digits_of(&field_text(view, 0, cx)))),
        name: field_text(view, usize::from(number_field), cx),
        month: *month,
        year: *year,
    })
}

pub(super) fn save_card(
    view: &mut SettingsWindowView,
    profile: ProfileId,
    cx: &mut Context<SettingsWindowView>,
) {
    let Some(mut sent) = typed_card(view, cx) else {
        return;
    };
    let Some(Sheet::Card {
        saved,
        busy: busy @ false,
        error,
        ..
    }) = view.sub.sheet.as_mut()
    else {
        return;
    };
    if sent
        .number
        .as_ref()
        .is_some_and(|number| number.0.len() < 12)
    {
        return;
    }
    cx.notify();
    if digits_of(&sent.name).len() >= 12 {
        *error = Some(crate::i18n::t("The name can't contain a card number.").to_owned());
        return;
    }
    *busy = true;
    *error = None;
    let id = saved.as_ref().map(|card| card.id.as_str());
    let save = SettingsCall::SaveCard {
        profile,
        card: data::card_input(id, &sent.name, sent.month, sent.year),
        number: sent.number.clone(),
    };
    call_from_editor(view, save, cx, move |view, result, cx| {
        let now = typed_card(view, cx);
        let Some(Sheet::Card {
            saved,
            shown_number,
            busy,
            error,
            ..
        }) = view.sub.sheet.as_mut()
        else {
            return;
        };
        *busy = false;
        let problem = match &result {
            Err(refusal) if refusal == "invalid number" => "That isn't a valid card number.",
            _ => NOT_CONFIRMED,
        };
        let id = result
            .ok()
            .and_then(|answer| answer["id"].as_str().map(str::to_owned))
            .filter(|id| !id.is_empty());
        let Some(id) = id else {
            *error = Some(crate::i18n::t(problem).to_owned());
            return;
        };
        if sent.number.is_none() {
            sent.number = shown_number.clone();
        }
        if now.as_ref() == Some(&sent) {
            return close(view);
        }
        let card = saved.get_or_insert_default();
        card.id = id;
        if let Some(number) = &sent.number {
            card.last4 = number.0[number.0.len().saturating_sub(4)..].to_owned();
        }
        *shown_number = sent.number;
    });
}

fn close(view: &mut SettingsWindowView) {
    view.sub.sheet = None;
    view.sub.fields.clear();
}
