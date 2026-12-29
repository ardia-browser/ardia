use gpui::RenderImage;
use std::sync::{Arc, Weak};

use ardia_engine::{BrowserEngine, CaptureFrame, CapturedImage, EngineTabId, Reply};
use ardia_state::TabId;

use crate::capture::{PageCapture, PagePicture, copy_png_here, desktop_copy_reaches_clipboard};
use crate::coordinator::AppCoordinator;

pub(crate) static PAGES: AppCopies = AppCopies;

pub(crate) struct AppCopies;

impl PageCapture for AppCopies {
    fn takes_frames(&self) -> bool {
        false
    }

    fn take_frame(
        &self,
        app: &AppCoordinator,
        tab: EngineTabId,
        _job: u64,
    ) -> Reply<Option<CaptureFrame>> {
        match app.engine() {
            Some(engine) => engine.capture_frame(tab),
            None => Reply::err(ardia_engine::EngineError::Unsupported(
                "capture pages without an engine",
            )),
        }
    }

    fn cut_frame(
        &self,
        app: &AppCoordinator,
        frame: u64,
        _picture: &Arc<RenderImage>,
        area: ardia_engine::CaptureArea,
    ) -> Reply<CapturedImage> {
        match app.engine() {
            Some(engine) => engine.copy_capture(frame, area),
            None => Reply::err(ardia_engine::EngineError::Unsupported(
                "capture pages without an engine",
            )),
        }
    }

    fn begin_copy(&self, _: &dyn BrowserEngine, _: EngineTabId, _: u64) -> bool {
        true
    }

    fn copy_is_live(&self, _: &dyn BrowserEngine, _: u64) -> bool {
        true
    }

    fn wants_bitmap(&self, app: &AppCoordinator) -> bool {
        ardia_platform::OsKind::current().is_windows() && self.reaches_system_clipboard(app)
    }

    fn copy_image(
        &self,
        app: &AppCoordinator,
        picture: PagePicture,
        _: (f64, f64),
        _: u64,
        wanted: Weak<()>,
    ) -> Reply<CapturedImage> {
        copy_png_here(app, picture, self.reaches_system_clipboard(app), wanted)
    }

    fn reaches_system_clipboard(&self, app: &AppCoordinator) -> bool {
        desktop_copy_reaches_clipboard(app.hidden_instance(), crate::boot::native_wayland_host())
    }

    fn forward_current_scroll(&self, _: &AppCoordinator, _: &TabId, _: (f32, f32), _: (f32, f32)) {}
}
