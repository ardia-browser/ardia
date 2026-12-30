use gpui::{App, GpuFrameFailures};

pub(crate) fn lines(cx: &mut App) -> String {
    let graphics = cx.gpu_specs().or_else(|| {
        let mut windows = cx.active_window().into_iter().chain(cx.windows());
        windows.find_map(|handle| {
            handle
                .update(cx, |_, window, _| window.gpu_specs())
                .ok()
                .flatten()
        })
    });
    let Some(graphics) = graphics else {
        return describe("", None);
    };
    describe(&graphics.device_name, cx.gpu_frame_failures().as_ref())
}

fn describe(name: &str, failures: Option<&GpuFrameFailures>) -> String {
    let name = match name.trim() {
        "" => "unknown",
        name => name,
    };
    let failed = failures.map_or_else(String::new, |failures| match &failures.last {
        Some(last) => format!(
            "\nfailed frames: {}, last error: {}",
            failures.count,
            last.split_whitespace().collect::<Vec<_>>().join(" ")
        ),
        None => "\nfailed frames: none".to_owned(),
    });
    format!("graphics: {name}{failed}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{GpuSpecs, TestAppContext};

    fn card(name: &str) -> GpuSpecs {
        GpuSpecs {
            device_name: name.to_owned(),
            ..Default::default()
        }
    }

    #[gpui::test]
    fn a_report_asks_the_app_when_every_window_is_closed(cx: &mut TestAppContext) {
        let failures = GpuFrameFailures {
            count: 2,
            last: Some("Caused GPU Hang Error".to_owned()),
        };
        cx.set_gpu(Some(card("Apple M2 Pro")), failures);
        cx.add_empty_window()
            .update(|window, _| window.remove_window());
        assert!(cx.windows().is_empty());
        assert_eq!(
            cx.update(lines),
            "graphics: Apple M2 Pro\nfailed frames: 2, last error: Caused GPU Hang Error"
        );
    }

    #[gpui::test]
    fn a_report_without_a_card_says_nothing_about_frames(cx: &mut TestAppContext) {
        cx.set_gpu(None, GpuFrameFailures::default());
        assert_eq!(cx.update(lines), "graphics: unknown");
    }

    #[gpui::test]
    fn a_report_asks_a_window_when_the_app_cannot_name_the_card(cx: &mut TestAppContext) {
        cx.set_window_gpu(card("AMD Radeon"));
        assert_eq!(cx.update(lines), "graphics: unknown");
        cx.add_empty_window();
        assert_eq!(cx.update(lines), "graphics: AMD Radeon");
    }

    #[test]
    fn a_report_names_the_graphics_card_and_the_frames_it_failed() {
        let failed = |count, last: Option<&str>| GpuFrameFailures {
            count,
            last: last.map(str::to_owned),
        };
        for (name, failures, expected) in [
            ("", None, "graphics: unknown"),
            ("  ", None, "graphics: unknown"),
            ("AMD Radeon", None, "graphics: AMD Radeon"),
            (
                "Intel Iris Plus Graphics",
                Some(failed(0, None)),
                "graphics: Intel Iris Plus Graphics\nfailed frames: none",
            ),
            (
                "Intel Iris Plus Graphics",
                Some(failed(
                    812,
                    Some("MTLCommandBufferErrorDomain 2:\nCaused GPU Hang Error"),
                )),
                "graphics: Intel Iris Plus Graphics\nfailed frames: 812, last error: MTLCommandBufferErrorDomain 2: Caused GPU Hang Error",
            ),
        ] {
            assert_eq!(describe(name, failures.as_ref()), expected);
        }
    }
}
