use anyhow::{Context as _, Result};
use cosmic_text::Font;
use gpui::{
    Bounds, DevicePixels, IsZero as _, RenderGlyphParams, SUBPIXEL_VARIANTS_X, SUBPIXEL_VARIANTS_Y,
    Size, point, size,
};
use smallvec::SmallVec;
use std::sync::Arc;
use swash::{
    scale::{
        Render, ScaleContext, Source, StrikeWith,
        image::{Content, Image},
    },
    zeno::{Format, Vector},
};

const MAX_PENDING_IMAGE_BYTES: usize = 1024 * 1024;

pub(crate) struct GlyphFace {
    pub(crate) font: Arc<Font>,
    pub(crate) emoji_index: Option<u32>,
    pub(crate) coords: SmallVec<[i16; 2]>,
    pub(crate) slanted: bool,
}

pub(crate) struct GlyphRasterizer {
    scale_context: ScaleContext,
    pending_glyph_image: Option<(RenderGlyphParams, Image)>,
}

impl GlyphRasterizer {
    pub(crate) fn new() -> Self {
        Self {
            scale_context: ScaleContext::new(),
            pending_glyph_image: None,
        }
    }

    pub(crate) fn raster_bounds(
        &mut self,
        face: &GlyphFace,
        params: &RenderGlyphParams,
    ) -> Result<Bounds<DevicePixels>> {
        let image = self.render(face, params)?;
        let bounds = Bounds {
            origin: point(image.placement.left.into(), (-image.placement.top).into()),
            size: size(image.placement.width.into(), image.placement.height.into()),
        };
        self.pending_glyph_image = (!bounds.is_zero()
            && image.data.capacity() <= MAX_PENDING_IMAGE_BYTES)
            .then(|| (params.clone(), image));
        Ok(bounds)
    }

    #[profiling::function]
    pub(crate) fn rasterize(
        &mut self,
        face: &GlyphFace,
        params: &RenderGlyphParams,
        glyph_bounds: Bounds<DevicePixels>,
    ) -> Result<(Size<DevicePixels>, Vec<u8>)> {
        if glyph_bounds.size.width.0 == 0 || glyph_bounds.size.height.0 == 0 {
            anyhow::bail!("glyph bounds are empty");
        }

        let mut image = match self.pending_glyph_image.take_if(|(key, _)| key == params) {
            Some((_, image)) => image,
            None => self.render(face, params)?,
        };
        let pixels = match image.content {
            Content::Color | Content::SubpixelMask => {
                for pixel in image.data.chunks_exact_mut(4) {
                    pixel.swap(0, 2);
                }
                image.data
            }
            Content::Mask if params.subpixel_rendering => {
                image.data.iter().flat_map(|&a| [a, a, a, a]).collect()
            }
            Content::Mask => image.data,
        };
        Ok((glyph_bounds.size, pixels))
    }

    fn render(&mut self, face: &GlyphFace, params: &RenderGlyphParams) -> Result<Image> {
        if let Some(image) = face
            .emoji_index
            .and_then(|index| super::colr_v1::for_params(&face.font, index, params))
        {
            return Ok(image);
        }

        let mut scaler = self
            .scale_context
            .builder(face.font.as_swash())
            .size(f32::from(params.font_size) * params.scale_factor)
            .normalized_coords(&face.coords)
            .hint(true)
            .build();

        let sources: &[Source] = if face.slanted {
            &[Source::Outline]
        } else if params.is_emoji {
            &[
                Source::ColorOutline(0),
                Source::ColorBitmap(StrikeWith::BestFit),
                Source::Outline,
            ]
        } else {
            &[Source::Bitmap(StrikeWith::ExactSize), Source::Outline]
        };
        let format = if params.subpixel_rendering {
            Format::subpixel_bgra()
        } else {
            Format::Alpha
        };
        let mut renderer = Render::new(sources);
        renderer.format(format).offset(Vector::new(
            params.subpixel_variant.x as f32 / SUBPIXEL_VARIANTS_X as f32 / params.scale_factor,
            params.subpixel_variant.y as f32 / SUBPIXEL_VARIANTS_Y as f32 / params.scale_factor,
        ));
        if face.slanted {
            renderer.transform(Some(super::synthetic_italic::transform()));
        }

        let glyph_id: u16 = params.glyph_id.0.try_into()?;
        renderer
            .render(&mut scaler, glyph_id)
            .with_context(|| format!("unable to render glyph via swash for {params:?}"))
    }

    #[cfg(test)]
    pub(crate) fn pending_params(&self) -> Option<&RenderGlyphParams> {
        self.pending_glyph_image.as_ref().map(|(params, _)| params)
    }
}

#[cfg(test)]
mod tests {
    use crate::CosmicTextSystem;
    use anyhow::Result;
    use gpui::{FontRun, PlatformTextSystem, RenderGlyphParams, point, px};
    use std::{borrow::Cow, sync::mpsc, thread, time::Duration};

    const PLEX: &[u8] =
        include_bytes!("../../../gpui/resources/fonts/ibm-plex-sans/IBMPlexSans-Regular.ttf");

    fn glyph() -> Result<(CosmicTextSystem, RenderGlyphParams)> {
        let system = CosmicTextSystem::new_without_system_fonts("IBM Plex Sans");
        system.add_fonts(vec![Cow::Borrowed(PLEX)])?;
        let font_id = system.font_id(&gpui::font("IBM Plex Sans"))?;
        let glyph_id = system.glyph_for_char(font_id, 'M').expect("glyph");
        let params = RenderGlyphParams {
            font_id,
            glyph_id,
            font_size: px(16.),
            subpixel_variant: point(0, 0),
            scale_factor: 1.,
            is_emoji: false,
            subpixel_rendering: false,
            dilation: 0,
        };
        Ok((system, params))
    }

    #[test]
    fn a_glyph_renders_while_another_thread_reads_the_text_system() -> Result<()> {
        let (system, params) = glyph()?;
        let (sender, receiver) = mpsc::channel();
        thread::scope(|scope| {
            let reader = system.0.read();
            let raster = scope.spawn(|| {
                let bounds = system.glyph_raster_bounds(&params)?;
                sender.send(system.rasterize_glyph(&params, bounds)?)?;
                anyhow::Ok(())
            });
            let drawn = receiver.recv_timeout(Duration::from_secs(5));
            drop(reader);
            raster.join().expect("raster panicked")?;
            let (size, pixels) = drawn.expect("the raster waited for the text system's lock");
            assert_eq!(pixels.len(), (size.width.0 * size.height.0) as usize);
            Ok(())
        })
    }

    #[test]
    fn layout_and_font_lookups_run_while_a_glyph_renders() -> Result<()> {
        let (system, params) = glyph()?;
        let (sender, receiver) = mpsc::channel();
        thread::scope(|scope| {
            let rendering = system.1.lock();
            let text = scope.spawn(|| {
                system.font_id(&gpui::font("IBM Plex Sans").bold())?;
                let run = FontRun {
                    len: 4,
                    font_id: params.font_id,
                };
                sender.send(system.layout_line("Main", px(16.), &[run]).width)?;
                anyhow::Ok(())
            });
            let width = receiver.recv_timeout(Duration::from_secs(5));
            drop(rendering);
            text.join().expect("layout panicked")?;
            assert!(width.expect("layout waited for the glyph raster") > px(0.));
            Ok(())
        })
    }
}
