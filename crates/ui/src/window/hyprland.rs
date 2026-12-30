use std::ffi::{OsStr, OsString};

mod linux;

const CLASS: &str = "ardia-background";
const NO_FOCUS_RULES: [&str; 3] = [
    r#"eval hl.window_rule({ name = "ardia-background", match = { class = "^ardia-background$" }, no_initial_focus = true })"#,
    "keyword windowrule match:class ^ardia-background$, no_initial_focus on",
    "keyword windowrulev2 noinitialfocus, class:^ardia-background$",
];

enum Session {
    Socket(OsString),
    HostRule,
}

fn valid_signature(value: &OsStr) -> bool {
    !value.is_empty() && value != "." && value != ".." && !value.as_encoded_bytes().contains(&b'/')
}

fn background_session() -> Option<Session> {
    if !super::keeps_key_look() {
        return None;
    }
    let signature =
        std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE").filter(|value| valid_signature(value));
    if std::env::var_os(super::FLATPAK_ID_ENV).is_some()
        && (signature.is_some()
            || std::env::var("XDG_CURRENT_DESKTOP").is_ok_and(|desktop| {
                desktop
                    .split(':')
                    .any(|name| name.trim().eq_ignore_ascii_case("Hyprland"))
            }))
    {
        return Some(Session::HostRule);
    }
    signature.map(Session::Socket)
}

pub(super) fn background_class() -> Option<&'static str> {
    background_session().map(|_| CLASS)
}

pub fn keep_background_windows_unfocused() {
    let Some(session) = background_session() else {
        return;
    };
    let Session::Socket(signature) = session else {
        log::warn!(
            "For unfocused Flatpak launches, add a no_initial_focus rule for ^{CLASS}$ to the host Hyprland config."
        );
        return;
    };
    let watching = linux::on_config_reload(&signature, ask_for_the_rule);
    ask_for_the_rule(&signature);
    if let Err(problem) = watching {
        log::warn!("background windows may take the keyboard after Hyprland reloads: {problem}");
    }
}

fn ask_for_the_rule(signature: &OsStr) {
    if let Err(refusal) = send_rule(|rule| linux::ask(signature, rule)) {
        log::warn!(
            "Hyprland may give background windows the keyboard: it didn't take the rule against that ({refusal}). Add a no_initial_focus window rule for the class {CLASS} to your Hyprland config."
        );
    }
}

fn send_rule(mut ask: impl FnMut(&str) -> std::io::Result<bool>) -> Result<(), String> {
    let mut answers = Vec::new();
    for rule in NO_FOCUS_RULES {
        match ask(rule) {
            Ok(true) => return Ok(()),
            Ok(false) => answers.push("rule rejected".to_owned()),
            Err(error) => answers.push(error.to_string()),
        }
    }
    Err(answers.join("; "))
}

#[cfg(test)]
mod tests;
