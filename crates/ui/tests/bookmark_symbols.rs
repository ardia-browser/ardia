use gpui::{TestAppContext, black, point, px, size};
use ui::MockUiHost;
use ui::bookmarks_bar::{fit, sf, sf_semibold};
use ui::icon_picker::symbols::SymbolWeight;
use ui::primitives::symbol_glyphs::{
    MaskSeed, SymbolMask, drawn_mask_seeds, set_symbol_names, set_symbol_renderer,
};

#[gpui::test]
fn bookmark_symbols_follow_the_window_scale_and_theme(cx: &mut TestAppContext) {
    let host = MockUiHost::fresh();
    let visual = cx.add_empty_window();
    assert!(set_symbol_renderer(|_, _| Some(SymbolMask {
        pixels_wide: 1,
        pixels_high: 1,
        alpha: vec![255],
        width: 1.0,
        height: 1.0,
        ink_offset: (0.0, 0.0),
    })));
    for themed in [false, true] {
        let (folder, chevron) = if themed {
            set_symbol_names(
                [
                    ("folder".into(), "books.vertical".into()),
                    ("chevron.right".into(), "arrow.right".into()),
                ]
                .into(),
            );
            ("books.vertical", "arrow.right")
        } else {
            ("folder", "chevron.right")
        };
        for scale in [1.0, 2.0] {
            let frame = size(px(fit::ICON_BOX), px(fit::ICON_BOX));
            for name in ["folder", "folder.fill"] {
                visual.draw(point(px(0.), px(0.)), frame, |window, _| {
                    window.set_scale_factor(scale);
                    sf(host.as_ref(), name, fit::ICON, fit::ICON_BOX, black())
                });
            }
            visual.draw(point(px(0.), px(0.)), frame, |window, _| {
                window.set_scale_factor(scale);
                sf_semibold(
                    host.as_ref(),
                    "chevron.right",
                    10.,
                    fit::MENU_CHEVRON_BOX,
                    black(),
                )
            });
            let masks = drawn_mask_seeds(32);
            for (name, point_size, weight) in [
                (folder, fit::ICON, SymbolWeight::Regular),
                ("folder.fill", fit::ICON, SymbolWeight::Regular),
                (chevron, 10., SymbolWeight::Semibold),
            ] {
                let wanted = MaskSeed {
                    name: name.into(),
                    point_size,
                    weight,
                    scale,
                    fit: 1.0,
                };
                assert!(masks.contains(&wanted), "missing {wanted:?} in {masks:?}");
            }
        }
    }
}
