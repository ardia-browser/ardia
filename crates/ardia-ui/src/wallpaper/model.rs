use std::sync::{Arc, OnceLock};

use ardia_theme::{ProfileColor, ProfileTheme, RgbaColor};
use chrono::NaiveDate;
use gpui::{Image, ImageFormat};
use serde::{Deserialize, Serialize};

use super::photo;
use crate::theme_editor::image_theme;

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub(crate) enum Mode {
    #[default]
    Default,
    Dawn,
    Morning,
    Daily,
    Solid,
    Custom,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub(crate) struct Frame {
    pub x: f32,
    pub y: f32,
    pub zoom: f32,
}

impl Default for Frame {
    fn default() -> Self {
        Self {
            x: 0.5,
            y: 0.5,
            zoom: 1.,
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct Preferences {
    pub mode: Mode,
    pub color: u32,
    pub contain: bool,
    pub window_background: bool,
    pub match_colors: bool,
    pub tint: Option<u32>,
    pub strength: f32,
    frames: [Frame; 4],
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            mode: Mode::Default,
            color: ProfileColor::Blue.spec().swatch.to_u32() >> 8,
            contain: false,
            window_background: true,
            match_colors: true,
            tint: None,
            strength: 0.76,
            frames: [Frame::default(); 4],
        }
    }
}

impl Preferences {
    fn frame_index(self) -> Option<usize> {
        match self.mode {
            Mode::Default | Mode::Solid => None,
            Mode::Dawn => Some(0),
            Mode::Morning => Some(1),
            Mode::Daily => Some(2),
            Mode::Custom => Some(3),
        }
    }

    pub fn frame(self) -> Frame {
        self.frame_index()
            .map(|i| self.frames[i])
            .unwrap_or_default()
    }

    pub fn set_frame(&mut self, frame: Frame) {
        if let Some(i) = self.frame_index() {
            self.frames[i] = frame;
        }
    }

    pub(super) fn normalize(&mut self, has_photo: bool) {
        if !has_photo {
            self.frames[3] = Frame::default();
            if self.mode == Mode::Custom {
                self.mode = Mode::Default;
            }
        }
        for frame in &mut self.frames {
            frame.x = frame.x.clamp(0., 1.);
            frame.y = frame.y.clamp(0., 1.);
            frame.zoom = frame.zoom.clamp(1., 3.);
        }
        self.strength = self.strength.clamp(0., 1.);
        self.color &= u32::MAX >> 8;
        self.tint = self.tint.map(|rgb| rgb & (u32::MAX >> 8));
    }
}

#[derive(Clone, PartialEq)]
pub(crate) struct Backdrop {
    pub image: Option<Arc<Image>>,
    pub size: (u32, u32),
    pub color: u32,
    pub contain: bool,
    pub frame: Frame,
    pub window_background: bool,
    pub tint: Option<u32>,
    pub strength: f32,
    pub theme: Option<Arc<ProfileTheme>>,
}

#[derive(Clone, PartialEq)]
pub(super) struct Picture {
    pub image: Arc<Image>,
    size: (u32, u32),
    theme: Arc<ProfileTheme>,
}

impl Picture {
    pub fn jpeg(bytes: Vec<u8>) -> anyhow::Result<Self> {
        anyhow::ensure!(bytes.starts_with(&[0xff, 0xd8]), "Expected a JPEG");
        Self::sample(Arc::new(Image::from_bytes(ImageFormat::Jpeg, bytes)))
    }

    pub fn sample(image: Arc<Image>) -> anyhow::Result<Self> {
        let size =
            photo::dimensions(&image.bytes).ok_or_else(|| anyhow::anyhow!("Invalid dimensions"))?;
        let (palette, dark) =
            photo::palette(&image.bytes).ok_or_else(|| anyhow::anyhow!("Invalid image"))?;
        Ok(Self {
            image,
            size,
            theme: Arc::new(image_theme(palette, dark)),
        })
    }
}

pub(crate) fn scene(morning: bool) -> Arc<Image> {
    static IMAGES: [OnceLock<Arc<Image>>; 2] = [const { OnceLock::new() }; 2];
    IMAGES[usize::from(morning)]
        .get_or_init(|| {
            Arc::new(Image::from_bytes(
                ImageFormat::Webp,
                photo::scene(morning).to_vec(),
            ))
        })
        .clone()
}

pub(super) fn morning_on(day: NaiveDate) -> bool {
    (day - NaiveDate::default()).num_days().rem_euclid(2) == 1
}

#[derive(Clone, Default)]
pub(super) struct Selection {
    pub prefs: Preferences,
    pub photo: Option<Picture>,
}

impl Selection {
    pub fn backdrop(&self, scenes: Option<&[Picture; 2]>, morning: bool) -> Option<Backdrop> {
        let prefs = self.prefs;
        let picture = match prefs.mode {
            Mode::Default => return None,
            Mode::Dawn => Some(&scenes?[0]),
            Mode::Morning => Some(&scenes?[1]),
            Mode::Daily => Some(&scenes?[usize::from(morning)]),
            Mode::Custom => Some(self.photo.as_ref()?),
            Mode::Solid => None,
        };
        let theme = prefs.match_colors.then(|| {
            picture.map(|p| p.theme.clone()).unwrap_or_else(|| {
                Arc::new(image_theme(
                    [prefs.color; 2],
                    !RgbaColor::hex(prefs.color).is_light(),
                ))
            })
        });
        Some(Backdrop {
            image: picture.map(|p| p.image.clone()),
            size: picture.map_or((1, 1), |p| p.size),
            color: prefs.color,
            contain: prefs.contain && prefs.frame() == Frame::default(),
            frame: prefs.frame(),
            window_background: prefs.window_background,
            tint: prefs.tint,
            strength: prefs.strength,
            theme,
        })
    }
}
