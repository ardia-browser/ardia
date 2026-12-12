use crate::icon_picker::symbols::SymbolWeight;
pub use crate::primitives::symbol_glyphs::symbol_fit;
use crate::primitives::symbol_glyphs::{
    InkGained, SymbolGlyph, SymbolMask, SymbolRaster, cached_symbol_mask, drawn_symbol_name,
    fitted_symbol_glyph, glyph_bounds, ink_gained_for,
};
use crate::scale::px;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui::{
    App, Bounds, ContentMask, Element, GlobalElementId, Hsla, InspectorElementId, LayoutId, Pixels,
    SharedString, Style, TimedTransformation, Transformation, TransformationMatrix, Window, size,
};

pub use crate::primitives::icon_glyphs::Icon;

pub struct IconElement {
    icon: Icon,
    size: Pixels,
    color: Hsla,
    weight: SymbolWeight,
    centres_ink: bool,
    symbol: Option<SharedString>,
    spin: Option<Duration>,
    fit: Option<(f32, f32)>,
    pieces: Option<GlyphPieces>,
    under: Option<&'static str>,
}

pub struct PlacedGlyph {
    pub bounds: Bounds<Pixels>,
    pub scale_factor: f32,
    pub point: f32,
    pub mask: Option<Arc<SymbolMask>>,
    pub gained: Option<Arc<InkGained>>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GlyphPiece {
    pub clip: Bounds<Pixels>,
    pub opacity: f32,
    pub scale: f32,
    pub glyph: Option<&'static str>,
    pub over: Option<f32>,
}

impl GlyphPiece {
    pub fn of_own(clip: Bounds<Pixels>, opacity: f32, scale: f32) -> Self {
        GlyphPiece {
            clip,
            opacity,
            scale,
            glyph: None,
            over: None,
        }
    }
}

pub type GlyphPieces = Rc<dyn Fn(&PlacedGlyph) -> Vec<GlyphPiece>>;

impl Icon {
    pub fn from_symbol(name: &str) -> Option<Icon> {
        Icon::ALL
            .iter()
            .copied()
            .find(|glyph| glyph.symbol_name() == name)
    }

    pub fn symbol_name(self) -> &'static str {
        let key = self.key();
        key.strip_prefix("ardia-icon:").unwrap_or(key)
    }
}

pub fn icon(icon: Icon, side: f32, color: impl Into<Hsla>) -> IconElement {
    IconElement {
        icon,
        size: px(side),
        color: color.into(),
        weight: SymbolWeight::Regular,
        centres_ink: false,
        symbol: None,
        spin: None,
        fit: None,
        pieces: None,
        under: None,
    }
}

pub fn symbol_icon(
    name: impl Into<SharedString>,
    fallback: Icon,
    side: f32,
    color: impl Into<Hsla>,
) -> IconElement {
    let name = name.into();
    let mut element = icon(
        Icon::from_symbol(name.as_ref()).unwrap_or(fallback),
        side,
        color,
    );
    element.symbol = Some(name);
    element
}

impl IconElement {
    pub fn weight(mut self, weight: SymbolWeight) -> Self {
        self.weight = weight;
        self
    }

    pub fn centres_ink(mut self) -> Self {
        self.centres_ink = true;
        self
    }

    pub fn spinning(mut self, turn: Duration) -> Self {
        self.spin = Some(turn);
        self
    }

    pub fn fit_within(mut self, width: f32, height: f32) -> Self {
        self.fit = Some((width, height));
        self
    }

    pub fn in_pieces(mut self, pieces: GlyphPieces) -> Self {
        self.pieces = Some(pieces);
        self
    }

    pub fn over_glyph(mut self, under: &'static str) -> Self {
        self.under = Some(under);
        self
    }

    fn paint_pieces(
        &self,
        pieces: &GlyphPieces,
        glyph: SymbolGlyph,
        (frame, placed): (Bounds<Pixels>, Bounds<Pixels>),
        fit: f32,
        window: &mut Window,
    ) -> Result<(), anyhow::Error> {
        let scale_factor = window.scale_factor();
        let (point_size, weight) = (f32::from(self.size), self.weight);
        fn raster(
            name: &str,
            point_size: f32,
            weight: SymbolWeight,
            scale: f32,
        ) -> SymbolRaster<'_> {
            SymbolRaster {
                name,
                point_size,
                weight,
                scale,
            }
        }
        let own_name = self.symbol_raster_name();
        let mask = own_name.as_ref().and_then(|name| {
            cached_symbol_mask(&raster(name, point_size, weight, scale_factor), fit)
        });
        let other = |name: &str| {
            let drawn = drawn_symbol_name(name);
            fitted_symbol_glyph(
                &raster(&drawn, point_size, weight, scale_factor),
                fit,
                gpui::white(),
            )
            .map(|other| {
                let at = glyph_bounds(frame, &other, scale_factor, self.centres_ink);
                (other.image, at)
            })
        };
        let gained = self.under.and_then(|under| {
            other(under)?;
            let under = drawn_symbol_name(under);
            ink_gained_for(
                &raster(own_name.as_deref()?, point_size, weight, scale_factor),
                &raster(&under, point_size, weight, scale_factor),
                fit,
            )
        });
        let shown = pieces(&PlacedGlyph {
            bounds: placed,
            scale_factor,
            point: f32::from(self.size),
            mask,
            gained: gained.clone(),
        });
        for piece in shown {
            if piece.opacity <= 0.0 || piece.scale <= 0.0 || piece.clip.is_empty() {
                continue;
            }
            let base = match piece.glyph {
                None => Some((glyph.image.clone(), placed)),
                Some(name) => other(name),
            };
            let Some((image, at)) = base else {
                continue;
            };
            let over = piece.over.and_then(|share| {
                let gained = gained.as_ref()?;
                let column = |x: Pixels| {
                    (f32::from(x - at.origin.x) * scale_factor).round().max(0.0) as usize
                };
                gained
                    .any_in_columns(column(piece.clip.left()), column(piece.clip.right()))
                    .then(|| (gained.image.clone(), share))
            });
            let color = self.color;
            let paint = |window: &mut Window| {
                window.with_content_mask(Some(ContentMask { bounds: piece.clip }), |window| {
                    let unit = TransformationMatrix::unit();
                    match over {
                        None => window.paint_image_mask(
                            at,
                            image,
                            0,
                            unit,
                            color.opacity(piece.opacity.min(1.0)),
                        ),
                        Some((gained, share)) => window.with_opacity(
                            Some(color.a * piece.opacity.min(1.0)),
                            true,
                            |window| {
                                let solid = Hsla { a: 1.0, ..color };
                                window.paint_image_mask(at, image, 0, unit, solid)?;
                                window.paint_image_mask(
                                    at,
                                    gained,
                                    0,
                                    unit,
                                    solid.opacity(share.clamp(0.0, 1.0)),
                                )
                            },
                        ),
                    }
                })
            };
            if piece.scale < 1.0 {
                window.with_transform(
                    piece.clip.center(),
                    piece.scale,
                    gpui::radians(0.0),
                    paint,
                )?;
            } else {
                paint(window)?;
            }
        }
        Ok(())
    }

    fn symbol_raster_name(&self) -> Option<String> {
        Some(drawn_symbol_name(
            self.symbol
                .as_ref()
                .map_or(self.icon.symbol_name(), |name| name.as_ref()),
        ))
    }

    fn system_symbol(&self, window: &Window) -> Option<SymbolGlyph> {
        self.system_symbol_at(window.scale_factor(), 1.0)
    }

    fn fitted_symbol(&self, window: &Window) -> Option<(SymbolGlyph, f32)> {
        let glyph = self.system_symbol(window)?;
        let ratio = self.fit.map_or(1.0, |(width, height)| {
            symbol_fit(glyph.width, glyph.height, width, height)
        });
        if ratio >= 1.0 {
            return Some((glyph, 1.0));
        }
        let small = self.system_symbol_at(window.scale_factor(), ratio)?;
        Some((
            SymbolGlyph {
                ink_offset: (glyph.ink_offset.0 * ratio, glyph.ink_offset.1 * ratio),
                ..small
            },
            ratio,
        ))
    }

    fn system_symbol_at(&self, scale: f32, fit: f32) -> Option<SymbolGlyph> {
        let name = self.symbol_raster_name()?;
        fitted_symbol_glyph(
            &SymbolRaster {
                name: &name,
                point_size: f32::from(self.size),
                weight: self.weight,
                scale,
            },
            fit,
            gpui::white(),
        )
    }
}

impl Element for IconElement {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let style = Style {
            size: size(self.size.into(), self.size.into()),
            flex_shrink: 0.0,
            ..Style::default()
        };
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        _window: &mut Window,
        _cx: &mut App,
    ) -> Self::PrepaintState {
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        _prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        if self.color.a <= 0.0 {
            return;
        }
        if let Some((glyph, fit)) = self.fitted_symbol(window) {
            let placed = glyph_bounds(bounds, &glyph, window.scale_factor(), self.centres_ink);
            let painted = match (&self.pieces, self.spin) {
                (Some(pieces), _) => {
                    self.paint_pieces(pieces, glyph, (bounds, placed), fit, window)
                }
                (None, spin) => match spin {
                    Some(turn) => window.paint_animated_image_mask(
                        placed,
                        glyph.image,
                        0,
                        TimedTransformation::rotation(turn, Transformation::default())
                            .with_max_fps(30.0),
                        self.color,
                        cx,
                    ),
                    None => window.paint_image_mask(
                        placed,
                        glyph.image,
                        0,
                        TransformationMatrix::unit(),
                        self.color,
                    ),
                },
            };
            match painted {
                Ok(()) => return,
                Err(error) => log::debug!("symbol {} failed to paint: {error}", self.icon.key()),
            }
        }
        let painted = window.paint_svg(
            bounds,
            SharedString::new_static(self.icon.key()),
            Some(self.icon.svg().as_bytes()),
            TransformationMatrix::unit(),
            self.color,
            cx,
        );
        if let Err(error) = painted {
            log::debug!("icon {} failed to paint: {error}", self.icon.key());
        }
    }
}

#[cfg(test)]
mod tests {

    #[test]
    fn symbols_shrink_to_fit_their_frame_like_the_old_symbol_view() {
        assert_eq!(symbol_fit(16.0, 12.0, 16.0, 10.0), 10.0 / 12.0);
        assert_eq!(symbol_fit(10.0, 14.0, 16.0, 16.0), 1.0);
        assert_eq!(symbol_fit(20.0, 10.0, 16.0, 10.0), 0.8);
        assert_eq!(symbol_fit(0.0, 10.0, 16.0, 10.0), 1.0);
        let fitted = icon(Icon::PersonPair, 10.0, gpui::black()).fit_within(16.0, 10.0);
        assert_eq!(fitted.fit, Some((16.0, 10.0)));
    }

    #[test]
    fn any_system_symbol_name_draws_with_a_table_fallback() {
        let known = symbol_icon("doc.plaintext", Icon::Puzzle, 13.0, gpui::black());
        assert_eq!(known.icon, Icon::DocPlaintext);
        assert_eq!(known.symbol.as_deref(), Some("doc.plaintext"));
        let other = symbol_icon("no.such.symbol", Icon::Puzzle, 13.0, gpui::black());
        assert_eq!(other.icon, Icon::Puzzle);
        assert_eq!(other.symbol.as_deref(), Some("no.such.symbol"));
    }

    #[test]
    fn symbols_name_their_icons() {
        assert_eq!(Icon::from_symbol("doc.plaintext"), Some(Icon::DocPlaintext));
        assert_eq!(Icon::from_symbol("no.such.symbol"), None);
        assert_eq!(Icon::SidebarLeft.symbol_name(), "sidebar.left");
        assert_eq!(Icon::ArdiaMark.symbol_name(), "ardia.mark");
    }

    #[test]
    fn icons_draw_regular_until_asked_and_fall_back_to_svg_without_a_renderer() {
        let plain = icon(Icon::ChevronLeft, 13.0, gpui::black());
        assert_eq!(plain.weight, SymbolWeight::Regular);
        assert!(!plain.centres_ink);
        assert!(plain.spin.is_none());
        let tuned = plain.weight(SymbolWeight::Medium).centres_ink();
        assert_eq!(tuned.weight, SymbolWeight::Medium);
        assert!(tuned.centres_ink);
        assert!(
            symbol_glyph(
                &SymbolRaster {
                    name: Icon::ChevronLeft.symbol_name(),
                    point_size: 13.0,
                    weight: SymbolWeight::Medium,
                    scale: 2.0,
                },
                gpui::black(),
            )
            .is_none()
        );
    }

    use super::*;
    use crate::primitives::symbol_glyphs::symbol_glyph;
    use std::collections::HashSet;

    #[test]
    fn every_icon_has_a_unique_key_and_a_well_formed_svg() {
        let mut keys = HashSet::new();
        for icon in Icon::ALL {
            assert!(keys.insert(icon.key()), "{icon:?}");
            let svg = icon.svg();
            assert!(
                svg.starts_with("<svg ") && svg.ends_with("</svg>"),
                "{icon:?}"
            );
            assert_eq!(
                svg.matches('<').count(),
                svg.matches('>').count(),
                "{icon:?}"
            );
            assert_eq!(svg.matches('"').count() % 2, 0, "{icon:?}");
        }
        assert!(Icon::ALL.len() >= 70);
    }
}
