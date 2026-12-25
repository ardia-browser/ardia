use reader_core::PageTheme;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Theme {
    Paper,
    Sepia,
    Dark,
    Invert,
}

impl Theme {
    pub fn parse(s: Option<&str>) -> Result<Theme, String> {
        match s.unwrap_or("paper") {
            "paper" | "light" => Ok(Theme::Paper),
            "sepia" => Ok(Theme::Sepia),
            "dark" => Ok(Theme::Dark),
            "invert" => Ok(Theme::Invert),
            other => Err(format!(
                "unknown theme `{other}` (paper, light, sepia, dark or invert)"
            )),
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Theme::Paper => "paper",
            Theme::Sepia => "sepia",
            Theme::Dark => "dark",
            Theme::Invert => "invert",
        }
    }

    pub fn page_theme(self) -> PageTheme {
        PageTheme::from_dark(self == Theme::Dark)
    }

    pub fn apply(self, rgba: &mut [u8]) {
        match self {
            Theme::Paper | Theme::Dark => {}
            Theme::Sepia => {
                let lut = sepia_luts();
                for px in rgba.as_chunks_mut::<4>().0 {
                    px[0] = lut[0][px[0] as usize];
                    px[1] = lut[1][px[1] as usize];
                    px[2] = lut[2][px[2] as usize];
                }
            }
            Theme::Invert => {
                for px in rgba.as_chunks_mut::<4>().0 {
                    px[0] = 255 - px[0];
                    px[1] = 255 - px[1];
                    px[2] = 255 - px[2];
                }
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Look {
    pub theme: Theme,
    pub paper: Option<[u8; 3]>,
}

impl Look {
    pub fn name(self) -> String {
        match self.paper {
            Some([r, g, b]) => format!("{}-{r:02x}{g:02x}{b:02x}", self.theme.name()),
            None => self.theme.name().to_string(),
        }
    }

    pub fn apply(self, rgba: &mut [u8]) {
        match self.paper {
            Some(paper) => on_paper(rgba, self.theme, paper),
            None => self.theme.apply(rgba),
        }
    }

    pub fn apply_one(self, rgba: [u8; 4]) -> [u8; 4] {
        let mut px = rgba;
        self.apply(&mut px);
        px
    }
}

fn on_paper(rgba: &mut [u8], theme: Theme, paper: [u8; 3]) {
    let luts = paper_luts(theme, paper);
    for px in rgba.as_chunks_mut::<4>().0 {
        for (value, lut) in px.iter_mut().zip(&luts) {
            *value = lut[usize::from(*value)];
        }
    }
}

fn paper_luts(theme: Theme, paper: [u8; 3]) -> [[u8; 256]; 3] {
    let base = theme.page_theme().paper();
    std::array::from_fn(|c| {
        let (from, to) = (f32::from(base[c]), f32::from(paper[c]));
        std::array::from_fn(|value| {
            let value = value as f32;
            let mapped = if from >= 255.0 {
                value * to / 255.0
            } else {
                to + (value - from) * (255.0 - to) / (255.0 - from)
            };
            mapped.round().clamp(0.0, 255.0) as u8
        })
    })
}

pub fn as_ink(rgba: &mut [u8], ink: [u8; 3]) {
    for px in rgba.as_chunks_mut::<4>().0 {
        let low = px[0].min(px[1]).min(px[2]);
        let high = px[0].max(px[1]).max(px[2]);
        let alpha = 255 - low;
        if u16::from(high - low) * 4 <= u16::from(alpha) {
            *px = [ink[0], ink[1], ink[2], alpha];
            continue;
        }
        for c in &mut px[..3] {
            *c = (u16::from(*c - low) * 255 / u16::from(alpha)) as u8;
        }
        px[3] = alpha;
    }
}

fn sepia_luts() -> [[u8; 256]; 3] {
    let factors = [0.97f32, 0.94, 0.88];
    let mut out = [[0u8; 256]; 3];
    for (c, f) in factors.iter().enumerate() {
        for (v, slot) in out[c].iter_mut().enumerate() {
            *slot = (v as f32 * f).round().clamp(0.0, 255.0) as u8;
        }
    }
    out
}

pub fn solid(rgba: &[u8]) -> Option<[u8; 4]> {
    let first: [u8; 4] = rgba.get(..4)?.try_into().ok()?;
    rgba.as_chunks::<4>()
        .0
        .iter()
        .all(|p| *p == first)
        .then_some(first)
}

pub fn hex(c: [u8; 4]) -> String {
    format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
}

pub fn encode_bmp(width: u32, height: u32, rgba: &[u8]) -> Vec<u8> {
    let row = (width as usize * 3).div_ceil(4) * 4;
    let image = row * height as usize;
    let mut out = Vec::with_capacity(54 + image);
    out.extend_from_slice(b"BM");
    out.extend_from_slice(&((54 + image) as u32).to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&54u32.to_le_bytes());
    out.extend_from_slice(&40u32.to_le_bytes());
    out.extend_from_slice(&(width as i32).to_le_bytes());
    out.extend_from_slice(&(-(height as i32)).to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&24u16.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&(image as u32).to_le_bytes());
    out.extend_from_slice(&2835i32.to_le_bytes());
    out.extend_from_slice(&2835i32.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    let pad = row - width as usize * 3;
    for line in rgba.chunks_exact(width as usize * 4).take(height as usize) {
        for px in line.as_chunks::<4>().0 {
            out.extend_from_slice(&[px[2], px[1], px[0]]);
        }
        out.extend(std::iter::repeat_n(0u8, pad));
    }
    out
}

pub fn write_staged(path: &Path, bytes: &[u8]) -> std::io::Result<PathBuf> {
    static STAGED: AtomicU64 = AtomicU64::new(0);
    let turn = STAGED.fetch_add(1, Ordering::Relaxed);
    let staged = path.with_file_name(format!(".ardia-{}-{turn}.tmp", std::process::id()));
    let mut file = std::fs::File::create_new(&staged)?;
    if let Err(e) = file.write_all(bytes) {
        drop(file);
        let _ = std::fs::remove_file(&staged);
        return Err(e);
    }
    Ok(staged)
}

pub fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let tmp = write_staged(path, bytes)?;
    if let Err(e) = std::fs::rename(&tmp, path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_takes_the_window_color_and_keeps_its_ink() {
        let warm = [46, 38, 40];
        let mut dark = [24, 24, 26, 255, 255, 255, 255, 255, 0, 0, 0, 255];
        on_paper(&mut dark, Theme::Dark, warm);
        assert_eq!(dark[..3], warm);
        assert_eq!(dark[4..7], [255; 3]);
        assert!(
            dark[8..11]
                .iter()
                .zip(warm)
                .all(|(ink, paper)| *ink < paper)
        );
        let mut light = [255, 255, 255, 255, 0, 0, 0, 255];
        on_paper(&mut light, Theme::Paper, [250, 244, 245]);
        assert_eq!(light[..3], [250, 244, 245]);
        assert_eq!(light[4..7], [0; 3]);
    }

    #[test]
    fn a_written_file_leaves_its_neighbors_alone() {
        let dir = std::env::temp_dir().join(format!("darkline-staged-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (report, neighbor) = (dir.join("report.pdf"), dir.join("report.tmp"));
        std::fs::write(&neighbor, b"mine").unwrap();
        write_atomic(&report, b"new").unwrap();
        assert_eq!(std::fs::read(&neighbor).unwrap(), b"mine");
        assert_eq!(std::fs::read(&report).unwrap(), b"new");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn dark_pages_are_drawn_dark_and_never_filtered_afterwards() {
        assert_eq!(Theme::Dark.page_theme(), PageTheme::Night);
        for theme in [Theme::Paper, Theme::Sepia, Theme::Invert] {
            assert_eq!(theme.page_theme(), PageTheme::Original);
        }
        let photo = [200, 40, 30, 255];
        let plain = |theme| Look { theme, paper: None };
        assert_eq!(plain(Theme::Dark).apply_one(photo), photo);
        assert_eq!(plain(Theme::Invert).apply_one(photo), [55, 215, 225, 255]);
    }
}
