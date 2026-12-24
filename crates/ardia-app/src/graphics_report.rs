use gpui::App;

pub(crate) fn line(cx: &mut App) -> String {
    let windows = cx.active_window().into_iter().chain(cx.windows());
    let name = windows.collect::<Vec<_>>().into_iter().find_map(|handle| {
        handle
            .update(cx, |_, window, _| window.gpu_specs())
            .ok()
            .flatten()
            .map(|graphics| graphics.device_name)
    });
    describe(name.as_deref())
}

fn describe(name: Option<&str>) -> String {
    let name = name.map(str::trim).filter(|name| !name.is_empty());
    format!("graphics: {}", name.unwrap_or("unknown"))
}

#[cfg(test)]
mod tests {
    use super::describe;

    #[test]
    fn a_report_names_the_graphics_card_or_says_it_is_unknown() {
        assert_eq!(
            describe(Some("Intel Iris Plus Graphics")),
            "graphics: Intel Iris Plus Graphics"
        );
        for unknown in [None, Some(""), Some("  ")] {
            assert_eq!(describe(unknown), "graphics: unknown");
        }
    }
}
