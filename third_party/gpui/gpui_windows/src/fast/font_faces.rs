use std::sync::Arc;

use collections::HashMap;
use gpui::FontId;
use windows::{
    Win32::Graphics::DirectWrite::IDWriteFontFace3,
    core::{IUnknown, Interface},
};

use crate::direct_write::FontInfo;

pub(crate) const MAX_FALLBACK_FACES: usize = 256;

#[derive(Default)]
pub(crate) struct FontFaceIds {
    faces: HashMap<usize, (IDWriteFontFace3, FontId)>,
}

fn identity(face: &IDWriteFontFace3) -> usize {
    face.cast::<IUnknown>().unwrap().as_raw().addr()
}

impl FontFaceIds {
    pub(crate) fn get(&self, face: &IDWriteFontFace3) -> Option<FontId> {
        self.faces.get(&identity(face)).map(|(_, font_id)| *font_id)
    }

    pub(crate) fn insert(
        &mut self,
        face: &IDWriteFontFace3,
        font_id: FontId,
        fonts: &[Arc<FontInfo>],
    ) {
        if self.faces.len() >= fonts.len() + MAX_FALLBACK_FACES {
            self.faces
                .retain(|_, (face, font_id)| fonts[font_id.0].font_face == *face);
        }
        self.faces.insert(identity(face), (face.clone(), font_id));
    }
}
