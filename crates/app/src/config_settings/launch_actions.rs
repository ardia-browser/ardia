pub(crate) fn launch_action_problem(entry: &str) -> Option<String> {
    if let Some(problem) = state::commands::refusal_of(entry) {
        return Some(problem);
    }
    let (command, arg) = match entry.split_once(':') {
        Some((command, arg)) => (command, Some(arg)),
        None => (entry, None),
    };
    let Some(found) = crate::control_methods::catalog_command(command) else {
        return Some(format!("{command} isn't a command"));
    };
    if crate::control_methods::decision(found) != crate::control_methods::Decision::Run {
        return Some(format!("{command} can't run from launchActions"));
    }
    let variants: Vec<&str> = found.spec().variants.iter().map(|v| v.arg).collect();
    match arg {
        Some(arg) if !variants.contains(&arg) => Some(if variants.is_empty() {
            format!("{command} takes no argument")
        } else {
            format!("{command} takes one of: {}", variants.join(", "))
        }),
        _ => None,
    }
}
