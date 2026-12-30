use std::ffi::{OsStr, OsString};

#[cfg_attr(target_os = "linux", path = "hyprland/linux.rs")]
mod platform;

const SIGNATURE_ENV: &str = "HYPRLAND_INSTANCE_SIGNATURE";
const CLASS: &str = "ardia-background";
const NO_FOCUS_RULES: [&str; 3] = [
    r#"eval hl.window_rule({ name = "ardia-background", match = { class = "^ardia-background$" }, no_initial_focus = true })"#,
    "keyword windowrule match:class ^ardia-background$, no_initial_focus on",
    "keyword windowrulev2 noinitialfocus, class:^ardia-background$",
];

fn background_signature() -> Option<OsString> {
    if !super::hidden_instance(std::env::var(super::BACKGROUND_ENV).ok().as_deref()) {
        return None;
    }
    std::env::var_os(SIGNATURE_ENV)
}

pub(super) fn background_class() -> Option<&'static str> {
    background_signature().map(|_| CLASS)
}

pub fn keep_background_windows_unfocused() {
    let Some(signature) = background_signature() else {
        return;
    };
    let watching = platform::on_config_reload(&signature, ask_for_the_rule);
    ask_for_the_rule(&signature);
    if let Err(problem) = watching {
        log::warn!("background windows may take the keyboard after Hyprland reloads: {problem}");
    }
}

fn ask_for_the_rule(signature: &OsStr) {
    if let Err(refusal) = send_rule(signature) {
        log::warn!(
            "Hyprland may give background windows the keyboard: it didn't take the rule against that ({refusal}). Add a no_initial_focus window rule for the class {CLASS} to your Hyprland config."
        );
    }
}

fn send_rule(signature: &OsStr) -> Result<(), String> {
    let mut answers = Vec::new();
    for rule in NO_FOCUS_RULES {
        let answer = platform::ask(signature, rule).map_err(|error| error.to_string())?;
        if answer.trim() == "ok" {
            return Ok(());
        }
        answers.push(answer.trim().to_owned());
    }
    Err(answers.join("; "))
}
