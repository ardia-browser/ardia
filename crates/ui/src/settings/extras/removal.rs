use std::collections::hash_map::Entry;
use std::time::Duration;

use futures::future::{Either, select};
use gpui::{Context, Window};

use super::{Extras, RemovalNote};
use crate::host::{Confirmation, PluginCommand, PluginDetail};
use crate::plugins::model::{PluginRemoval, SecretsLeft};
use crate::settings::SettingsWindowView;
use crate::settings::subpages::Detail;

const SECRETS_ANSWER_DEADLINE: Duration = Duration::from_secs(10);

pub(super) fn remove_plugin(
    view: &mut SettingsWindowView,
    name: String,
    window: &mut Window,
    cx: &mut Context<SettingsWindowView>,
) {
    let Some(detail) = view.host.plugin_detail(&name) else {
        return;
    };
    let official = detail.official;
    let title = detail.title.clone();
    let consent = telemetry::counts::consent_in_scope();
    if let Entry::Occupied(mut noted) = view.extras.removal_notes.entry(name.clone()) {
        let note = noted.get_mut();
        note.removed = true;
        note.reason.clear();
        if note.secrets.is_empty() {
            noted.remove();
        }
    }
    let confirmed = view.host.plugin_removal_identity(&name);
    let answer = view
        .host
        .confirm_attached(window, cx, removal_question(&detail));
    cx.spawn(async move |this, cx| {
        if !answer.await.unwrap_or(false) {
            telemetry::counts::add_for(consent.as_ref(), "plugin_removals_cancelled", 1);
            return;
        }
        let Ok(Some(removing)) = this.update(cx, |view, cx| {
            if view.extras.removing.contains(&name) {
                return None;
            }
            view.extras.removing.push(name.clone());
            view.extras.relinking.remove(&name);
            cx.notify();
            Some(match &confirmed {
                Some(confirmed) => view.host.remove_confirmed_plugin(&name, confirmed),
                None => {
                    view.host.plugin_command(&name, PluginCommand::Remove);
                    let (tell, removal) = futures::channel::oneshot::channel();
                    let _ = tell.send(PluginRemoval {
                        removed: true,
                        ..PluginRemoval::default()
                    });
                    removal
                }
            })
        }) else {
            return;
        };
        let removal = removing.await.unwrap_or_default();
        let owner = NoteOwner {
            official,
            name: &name,
            title: &title,
        };
        if removal.removed && confirmed.is_some() {
            telemetry::counts::add_for(consent.as_ref(), "plugin_removals", 1);
        }
        let Ok(secrets) = this.update(cx, |view, cx| {
            view.extras.removing.retain(|removing| *removing != name);
            if removal.removed && view.detail() == Some(&Detail::Plugin(name.clone())) {
                view.leave_detail(cx);
            }
            match (official, removal.reason) {
                (true, Some(reason)) => {
                    view.extras.official_failures.insert(name.clone(), reason);
                }
                (true, None) => {
                    view.extras.official_failures.remove(&name);
                }
                (false, Some(reason)) => {
                    let note = user_note(&mut view.extras, &name, &title);
                    note.removed = removal.removed;
                    note.reason = reason;
                }
                (false, None) => {}
            }
            cx.notify();
            removal.secrets.map(|secrets| {
                view.extras.clearings += 1;
                let clearing = view.extras.clearings;
                view.extras.clearing.insert(name.clone(), clearing);
                (secrets, clearing)
            })
        }) else {
            return;
        };
        let Some((secrets, clearing)) = secrets else {
            return;
        };
        let SecretsLeft {
            meanwhile,
            mut left,
        } = secrets;
        let deadline = cx.background_executor().timer(SECRETS_ANSWER_DEADLINE);
        let quick = match select(&mut left, deadline).await {
            Either::Left((answer, _)) => Some(answer),
            Either::Right(_) => None,
        };
        let answer = match quick {
            Some(answer) => answer,
            None => {
                let _ = this.update(cx, |view, cx| {
                    if view.extras.clearing.get(&name) == Some(&clearing)
                        && (!official || view.host.plugin_detail(&name).is_none())
                    {
                        say(&mut view.extras, owner, &meanwhile);
                        cx.notify();
                    }
                });
                left.await
            }
        };
        let answer = answer.unwrap_or_else(|_| Some(meanwhile.clone()));
        let _ = this.update(cx, |view, cx| {
            if view.extras.clearing.get(&name) != Some(&clearing) {
                return;
            }
            unsay(&mut view.extras, owner, &meanwhile);
            if let Some(left) = answer {
                say(&mut view.extras, owner, &left);
            }
            cx.notify();
        });
    })
    .detach();
}

#[derive(Clone, Copy)]
struct NoteOwner<'a> {
    official: bool,
    name: &'a str,
    title: &'a str,
}

fn user_note<'a>(extras: &'a mut Extras, name: &str, title: &str) -> &'a mut RemovalNote {
    let note = extras
        .removal_notes
        .entry(name.to_owned())
        .or_insert_with(|| RemovalNote {
            removed: true,
            title: String::new(),
            reason: String::new(),
            secrets: String::new(),
        });
    title.clone_into(&mut note.title);
    note
}

fn say(extras: &mut Extras, owner: NoteOwner, text: &str) {
    if !owner.official {
        text.clone_into(&mut user_note(extras, owner.name, owner.title).secrets);
        return;
    }
    let note = extras
        .official_failures
        .entry(owner.name.to_owned())
        .or_default();
    if !note.is_empty() {
        note.push(' ');
    }
    note.push_str(text);
}

fn unsay(extras: &mut Extras, owner: NoteOwner, text: &str) {
    if !owner.official {
        if let Some(note) = extras.removal_notes.get_mut(owner.name) {
            note.secrets.clear();
            if note.reason.is_empty() {
                extras.removal_notes.remove(owner.name);
            }
        }
        return;
    }
    let Some(note) = extras.official_failures.get_mut(owner.name) else {
        return;
    };
    let Some(kept) = note.strip_suffix(text) else {
        return;
    };
    let kept = kept.trim_end().len();
    note.truncate(kept);
    if note.is_empty() {
        extras.official_failures.remove(owner.name);
    }
}

fn removal_question(detail: &PluginDetail) -> Confirmation {
    Confirmation {
        title: format!("Remove {}?", detail.title),
        message: if detail.official {
            "Its download and its commands on your PATH are removed. Its data and secrets stay, so installing it again picks up where you left off.".to_owned()
        } else {
            "It's deleted from Ardia's plugins folder, along with the access you gave it and the secrets it saved, such as sign-ins. Its other data stays."
                .to_owned()
        },
        confirm: "Remove".to_owned(),
        destructive: true,
    }
}
