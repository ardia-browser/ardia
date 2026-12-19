#![cfg(target_os = "macos")]

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{
    AppContext, Context, HeadlessAppContext, Hsla, IntoElement, ParentElement, Render, Styled,
    Window, WindowHandle, div, px, size,
};
use image::{Rgba, RgbaImage};

use ardia_ui::icon_picker::symbols::SymbolWeight;
use ardia_ui::library::footer_button::{ButtonState, Footer, Seen, button_size, step};
use ardia_ui::library::glyph::{self, Family, Mark, Shown};
use ardia_ui::library::motion::{self, Swap};
use ardia_ui::primitives::theme_bridge::hsla;

const FRAME_STEP: Duration = Duration::from_nanos(16_666_667);
const SCALE: f32 = 2.0;
const MARGIN: f32 = 6.0;
const PER_ROW: u32 = 16;

struct Probe {
    frame: f32,
    fill: Hsla,
    edge: Hsla,
    shown: Vec<Shown>,
}

impl Render for Probe {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(self.fill)
            .child(
                div()
                    .relative()
                    .size(px(self.frame))
                    .border_1()
                    .border_color(self.edge)
                    .children(
                        self.shown
                            .iter()
                            .map(|shown| glyph::layered(self.frame, *shown)),
                    ),
            )
    }
}

struct Stage {
    cx: HeadlessAppContext,
    handle: WindowHandle<Probe>,
}

impl Stage {
    fn open(frame: f32) -> Stage {
        ardia_app::symbols::register_icon_symbols();
        let mut cx = HeadlessAppContext::with_platform(
            Arc::new(gpui::NoopTextSystem::new()),
            Arc::new(()),
            gpui_platform::current_headless_renderer,
        );
        let roles = ardia_theme::tokens::roles(false);
        let side = frame + 2.0 * MARGIN;
        let handle = cx
            .open_window(size(px(side), px(side)), |_, cx| {
                cx.new(|_| Probe {
                    frame,
                    fill: Hsla {
                        a: 1.0,
                        ..hsla(roles.card)
                    },
                    edge: Hsla {
                        a: 0.12,
                        ..hsla(roles.icon)
                    },
                    shown: Vec::new(),
                })
            })
            .expect("a probe window");
        cx.simulate_window_scale_factor_change(handle.into(), SCALE);
        Stage { cx, handle }
    }

    fn at(&mut self, shown: Vec<Shown>) -> RgbaImage {
        self.cx
            .update_window(self.handle.into(), |view, window, cx| {
                let probe = view.downcast::<Probe>().expect("the probe");
                probe.update(cx, |probe, _| probe.shown = shown);
                window.refresh();
            })
            .expect("the probe is open");
        self.cx.run_until_parked();
        self.cx
            .capture_screenshot(self.handle.into())
            .expect("an offscreen render")
    }
}

fn ink() -> Hsla {
    hsla(ardia_theme::tokens::roles(false).text_primary)
}

fn strip(tiles: &[RgbaImage]) -> RgbaImage {
    let (w, h) = tiles.first().map_or((1, 1), RgbaImage::dimensions);
    let columns = (tiles.len() as u32).clamp(1, PER_ROW);
    let rows = (tiles.len() as u32).div_ceil(PER_ROW).max(1);
    let mut sheet = RgbaImage::from_pixel(
        columns * (w + 2),
        rows * (h + 2),
        Rgba([255, 255, 255, 255]),
    );
    for (index, tile) in tiles.iter().enumerate() {
        let index = index as u32;
        let x = (index % PER_ROW) * (w + 2);
        let y = (index / PER_ROW) * (h + 2);
        image::imageops::overlay(&mut sheet, tile, i64::from(x), i64::from(y));
    }
    sheet
}

fn out_dir() -> Option<PathBuf> {
    std::env::var_os("ARDIA_GLYPH_FILM").map(PathBuf::from)
}

fn keep(name: &str, tiles: &[RgbaImage]) {
    let Some(dir) = out_dir() else {
        return;
    };
    std::fs::create_dir_all(&dir).expect("the film folder");
    strip(tiles)
        .save(dir.join(format!("{name}.png")))
        .expect("the strip is written");
}

fn frames(length: Duration) -> impl Iterator<Item = Duration> {
    let count = (length.as_secs_f64() / FRAME_STEP.as_secs_f64()).ceil() as u32 + 3;
    (0..=count).map(|n| FRAME_STEP * n)
}

fn icon_only(mark: Mark) -> Mark {
    Mark {
        symbol: match mark.symbol {
            "photo.on.rectangle" => "ardia.film.photo",
            "arrow.down.circle" => "ardia.film.arrow",
            "square.stack" => "ardia.film.stack",
            "clock.arrow.circlepath" => "ardia.film.clock",
            "archivebox.fill" => "ardia.film.box",
            "checkmark.circle" => "ardia.film.check",
            "exclamationmark.triangle" => "ardia.film.warning",
            other => other,
        },
        ..mark
    }
}

#[derive(Clone, Copy)]
enum Path {
    Symbol,
    Icon,
}

impl Path {
    fn mark(self, mark: Mark) -> Mark {
        match self {
            Path::Symbol => mark,
            Path::Icon => icon_only(mark),
        }
    }

    fn label(self) -> &'static str {
        match self {
            Path::Symbol => "sf",
            Path::Icon => "icon",
        }
    }
}

fn film_rail(path: Path, name: &str, mark: Mark) {
    let mut stage = Stage::open(ardia_ui::library::rail::GLYPH_BOX);
    let mark = path.mark(mark);
    let tiles: Vec<RgbaImage> = frames(glyph::bounce_length(mark))
        .map(|t| {
            stage.at(vec![
                Shown::new(mark, ardia_ui::library::rail::GLYPH, ink())
                    .weight(SymbolWeight::Semibold)
                    .bounce(Some(t)),
            ])
        })
        .collect();
    keep(&format!("rail-{name}-{}", path.label()), &tiles);
}

fn film_rail_twice(path: Path, name: &str, mark: Mark, again: Duration) {
    let mut stage = Stage::open(ardia_ui::library::rail::GLYPH_BOX);
    let mark = path.mark(mark);
    let window = format!("film-{name}-{}", path.label());
    let base = Instant::now();
    let length = glyph::bounce_length(mark);
    motion::start_bounce(&window, "rail", base, false);
    let mut pressed_again = false;
    let tiles: Vec<RgbaImage> = frames(again + length)
        .map(|t| {
            if !pressed_again && t >= again {
                motion::start_bounce(&window, "rail", base + t, false);
                pressed_again = true;
            }
            let kick = motion::kick_at(&window, "rail", base + t, length);
            stage.at(vec![
                Shown::new(mark, ardia_ui::library::rail::GLYPH, ink())
                    .weight(SymbolWeight::Semibold)
                    .kick(kick),
            ])
        })
        .collect();
    keep(&format!("rail-{name}-repress-{}", path.label()), &tiles);
}

fn seen(open: bool, state: ButtonState, finished: bool) -> Seen {
    Seen {
        open,
        state,
        finished,
    }
}

fn footer_shown(path: Path, footer: &Footer, now: Instant) -> Vec<Shown> {
    let (boxed, _) = footer.boxed.shown(now);
    let (status, _) = footer.shown_status.shown(now);
    let (lid, _) = footer.lid.value(now);
    let shown = |mark: Mark| Shown::new(path.mark(mark), glyph_point(), ink());
    let mut all = Vec::new();
    if boxed.opacity > 0.0 {
        all.push(shown(glyph::ARCHIVE).lid(lid).family(Family {
            scale: boxed.scale,
            opacity: boxed.opacity,
        }));
    }
    if status.opacity > 0.0 {
        let family = |mark: Mark, scale: f32, opacity: f32| {
            shown(mark).family(Family {
                scale: status.scale * scale,
                opacity: status.opacity * opacity,
            })
        };
        match footer.replaced {
            Some((old, at)) => {
                let mut gone = Swap::new(true);
                gone.set(false, at, false);
                let mut came = Swap::new(false);
                came.set(true, at, false);
                let (gone, _) = gone.shown(now);
                let (came, _) = came.shown(now);
                all.push(family(old.mark(), gone.scale, gone.opacity));
                all.push(family(footer.status.mark(), came.scale, came.opacity));
            }
            None => all.push(family(footer.status.mark(), 1.0, 1.0)),
        }
    }
    all
}

fn glyph_point() -> f32 {
    ardia_ui::library::footer_button::GLYPH
}

fn film_footer(path: Path, name: &str, script: &[(Duration, Seen)], length: Duration) {
    let mut stage = Stage::open(button_size());
    let base = Instant::now();
    let mut footer = step(None, script[0].1, base, false).footer;
    let mut next = 1;
    let tiles: Vec<RgbaImage> = frames(length)
        .map(|t| {
            while next < script.len() && t >= script[next].0 {
                footer = step(Some(footer), script[next].1, base + t, false).footer;
                next += 1;
            }
            footer = step(Some(footer), script[next - 1].1, base + t, false).footer;
            stage.at(footer_shown(path, &footer, base + t))
        })
        .collect();
    keep(&format!("footer-{name}-{}", path.label()), &tiles);
}

fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

fn film_all(path: Path) {
    for (name, mark) in [
        ("media", glyph::MEDIA),
        ("downloads", glyph::DOWNLOADS),
        ("profiles", glyph::PROFILES),
        ("history", glyph::HISTORY),
    ] {
        film_rail(path, name, mark);
    }
    film_rail_twice(path, "media", glyph::MEDIA, ms(220));
    let idle = seen(false, ButtonState::Resting, false);
    let open = seen(true, ButtonState::Resting, false);
    let downloading = seen(false, ButtonState::Downloading, false);
    let finished = seen(false, ButtonState::Resting, true);
    let blocked = seen(false, ButtonState::Blocked, false);
    film_footer(
        path,
        "lid",
        &[(ms(0), idle), (ms(17), open), (ms(617), idle)],
        ms(1100),
    );
    film_footer(
        path,
        "lid-flick",
        &[(ms(0), idle), (ms(17), open), (ms(117), idle)],
        ms(700),
    );
    film_footer(
        path,
        "box-to-downloads",
        &[(ms(0), idle), (ms(17), downloading)],
        ms(700),
    );
    film_footer(
        path,
        "replace-finished",
        &[(ms(0), downloading), (ms(17), finished)],
        ms(700),
    );
    film_footer(
        path,
        "replace-blocked",
        &[(ms(0), downloading), (ms(17), blocked)],
        ms(700),
    );
}

#[test]
fn film_the_library_glyphs_on_the_symbol_path() {
    if out_dir().is_none() {
        return;
    }
    film_all(Path::Symbol);
}

#[test]
fn film_the_library_glyphs_on_the_icon_path() {
    if out_dir().is_none() {
        return;
    }
    film_all(Path::Icon);
}

fn ink_rows(image: &RgbaImage) -> Option<(u32, u32)> {
    let inked = |row: u32| (0..image.width()).any(|x| image.get_pixel(x, row).0[0] < 96);
    let top = (0..image.height()).find(|row| inked(*row))?;
    let bottom = (0..image.height()).rev().find(|row| inked(*row))?;
    Some((top, bottom))
}

#[test]
fn the_symbol_and_icon_paths_bounce_on_the_same_curve() {
    let heights = |path: Path| -> Vec<f32> {
        let mut stage = Stage::open(ardia_ui::library::rail::GLYPH_BOX);
        let mark = path.mark(glyph::MEDIA);
        let rest = {
            let (top, bottom) = ink_rows(&stage.at(vec![Shown::new(
                mark,
                ardia_ui::library::rail::GLYPH,
                ink(),
            )]))
            .expect("the glyph inks");
            (bottom - top) as f32
        };
        [0, 50, 190, 300, 410, 550, 720]
            .into_iter()
            .map(|n| {
                let image = stage.at(vec![
                    Shown::new(mark, ardia_ui::library::rail::GLYPH, ink()).bounce(Some(ms(n))),
                ]);
                let (top, bottom) = ink_rows(&image).expect("the glyph inks");
                (bottom - top) as f32 / rest
            })
            .collect()
    };
    let symbol = heights(Path::Symbol);
    let icon = heights(Path::Icon);
    for (at, (a, b)) in symbol.iter().zip(icon.iter()).enumerate() {
        assert!(
            (a - b).abs() < 0.04,
            "sample {at}: {a} on the symbol path, {b} on the icon path"
        );
    }
    let shape = motion::BOUNCE_SHAPE;
    let squashed = 1.0 - (1.0 - shape.squash) / 2.0;
    let swelled = 1.0 + (shape.peak - 1.0) / 2.0;
    assert!(symbol[2] < squashed && symbol[4] > swelled, "{symbol:?}");
    assert_eq!(symbol[6], 1.0);
}

const BEFORE_BAND: Rgba<u8> = Rgba([200, 60, 60, 255]);
const AFTER_BAND: Rgba<u8> = Rgba([40, 150, 80, 255]);
const BAND: u32 = 8;

fn stacked(rows: &[(RgbaImage, Rgba<u8>)]) -> RgbaImage {
    let width = rows
        .iter()
        .map(|(image, _)| image.width())
        .max()
        .unwrap_or(1)
        + BAND;
    let height = rows
        .iter()
        .map(|(image, _)| image.height() + 6)
        .sum::<u32>()
        .max(1);
    let mut sheet = RgbaImage::from_pixel(width, height, Rgba([255, 255, 255, 255]));
    let mut y = 0;
    for (image, band) in rows {
        for row in y..y + image.height() {
            for x in 0..BAND - 2 {
                sheet.put_pixel(x, row, *band);
            }
        }
        image::imageops::overlay(&mut sheet, image, i64::from(BAND), i64::from(y));
        y += image.height() + 6;
    }
    sheet
}

#[test]
fn compare_the_library_glyph_films() {
    let Some(root) = std::env::var_os("ARDIA_GLYPH_COMPARE").map(PathBuf::from) else {
        return;
    };
    let sheets: [(&str, &[&str]); 7] = [
        ("media", &["rail-media", "rail-media-repress"]),
        ("downloads", &["rail-downloads"]),
        ("profiles", &["rail-profiles"]),
        ("history", &["rail-history"]),
        (
            "archivebox",
            &["footer-lid", "footer-lid-flick", "footer-box-to-downloads"],
        ),
        ("checkmark", &["footer-replace-finished"]),
        ("exclamationmark", &["footer-replace-blocked"]),
    ];
    for (glyph, films) in sheets {
        let mut rows = Vec::new();
        for film in films {
            for path in ["sf", "icon"] {
                for (folder, band) in [("before", BEFORE_BAND), ("after", AFTER_BAND)] {
                    let file = root.join(folder).join(format!("{film}-{path}.png"));
                    if let Ok(image) = image::open(&file) {
                        rows.push((image.to_rgba8(), band));
                    }
                }
            }
        }
        stacked(&rows)
            .save(root.join(format!("compare-{glyph}.png")))
            .expect("the sheet is written");
    }
}
