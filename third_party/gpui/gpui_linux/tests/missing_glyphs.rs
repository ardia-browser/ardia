#![cfg(any(target_os = "linux", target_os = "freebsd"))]

use gpui::{
    FallbackFontClass, FontRun, MissingGlyph, MissingGlyphSink, PlatformTextSystem, font, px,
};
use gpui_wgpu::CosmicTextSystem;
use std::{
    borrow::Cow,
    sync::{Arc, mpsc},
    thread,
    time::Duration,
};

const UNCOVERED: &str = "\u{e000}";

struct ReentrantSink {
    text_system: Arc<CosmicTextSystem>,
    reports: mpsc::Sender<Vec<MissingGlyph>>,
}

impl MissingGlyphSink for ReentrantSink {
    fn report(&self, missing_glyphs: Vec<MissingGlyph>) {
        self.text_system
            .add_fonts(vec![Cow::Borrowed(include_bytes!("fonts/Mono.ttf"))])
            .unwrap();
        let font_id = self
            .text_system
            .font_id(&font("Ardia Test Primary"))
            .unwrap();
        self.text_system
            .layout_line("I", px(16.), &[FontRun { font_id, len: 1 }]);
        self.text_system.set_missing_glyph_sink(None);
        self.reports.send(missing_glyphs).unwrap();
    }
}

#[test]
fn missing_glyph_sinks_can_use_the_text_system() {
    for text in [UNCOVERED.to_owned(), format!("I\u{2029}{UNCOVERED}")] {
        let text_system = Arc::new(CosmicTextSystem::new_without_system_fonts(
            "Ardia Test Primary",
        ));
        text_system
            .add_fonts(vec![Cow::Borrowed(include_bytes!("fonts/Primary.ttf"))])
            .unwrap();
        let font_id = text_system.font_id(&font("Ardia Test Primary")).unwrap();
        let (reports, received) = mpsc::channel();
        text_system.set_missing_glyph_sink(Some(Arc::new(ReentrantSink {
            text_system: text_system.clone(),
            reports,
        })));

        let shaped = text.clone();
        thread::spawn(move || {
            let len = shaped.len();
            text_system.layout_line(&shaped, px(16.), &[FontRun { font_id, len }]);
        });
        let missing_glyphs = received
            .recv_timeout(Duration::from_secs(30))
            .expect("the sink finishes using the text system");
        assert!(
            missing_glyphs.contains(&MissingGlyph::new(
                UNCOVERED.into(),
                FallbackFontClass::Proportional
            )),
            "{text:?}: {missing_glyphs:?}"
        );
    }
}
