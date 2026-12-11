use std::sync::{Arc, OnceLock};

use gpui::{App, Image, ImageSource, RenderImage, Resource, Window};
use parking_lot::Mutex;

const MAX_RETIRED: usize = 16_384;

enum RetiredAsset {
    Encoded(Arc<Image>),
    Rendered(Arc<RenderImage>),
    Resource(Resource),
}

fn queue() -> &'static Mutex<Vec<RetiredAsset>> {
    static QUEUE: OnceLock<Mutex<Vec<RetiredAsset>>> = OnceLock::new();
    QUEUE.get_or_init(|| Mutex::new(Vec::new()))
}

fn push(asset: RetiredAsset) {
    let mut items = queue().lock();
    if items.len() >= MAX_RETIRED {
        let drop_count = MAX_RETIRED / 2;
        items.drain(..drop_count);
    }
    items.push(asset);
}

pub fn retire_image(image: Arc<Image>) {
    push(RetiredAsset::Encoded(image));
}

pub fn retire_render_image(image: Arc<RenderImage>) {
    push(RetiredAsset::Rendered(image));
}

pub fn retire_resource(resource: Resource) {
    push(RetiredAsset::Resource(resource));
}

pub fn drain_retired(window: &mut Window, cx: &mut App) {
    let items = {
        let mut guard = queue().lock();
        if guard.is_empty() {
            return;
        }
        std::mem::take(&mut *guard)
    };
    for item in items {
        let source = match item {
            RetiredAsset::Encoded(image) => ImageSource::Image(image),
            RetiredAsset::Rendered(image) => ImageSource::Render(image),
            RetiredAsset::Resource(resource) => ImageSource::Resource(resource),
        };
        source.drop_if_unshared(Some(window), cx);
    }
}

#[cfg(test)]
pub(crate) fn clear_for_tests() {
    queue().lock().clear();
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::ImageFormat;

    #[gpui::test]
    fn retiring_unshared_encoded_image_evicts_it_from_gpui_asset_cache(
        cx: &mut gpui::TestAppContext,
    ) {
        clear_for_tests();
        let mut png = Vec::new();
        image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(
            2,
            2,
            image::Rgba([255, 0, 0, 255]),
        ))
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .unwrap();
        let encoded = Arc::new(Image::from_bytes(ImageFormat::Png, png));
        let source_for_check = ImageSource::Image(Arc::clone(&encoded));

        let shared = Arc::clone(&encoded);
        struct Blank;
        impl gpui::Render for Blank {
            fn render(
                &mut self,
                _: &mut Window,
                _: &mut gpui::Context<Self>,
            ) -> impl gpui::IntoElement {
                gpui::div()
            }
        }
        let window = cx.add_window(|_, _| Blank);
        window
            .update(cx, |_, window, cx| {
                let _ = Arc::clone(&encoded).use_render_image(window, cx);
            })
            .unwrap();
        cx.run_until_parked();
        cx.read(|cx| {
            assert!(source_for_check.is_asset_cached(cx));
        });

        retire_image(encoded);
        window
            .update(cx, |_, window, cx| {
                drain_retired(window, cx);
            })
            .unwrap();
        cx.read(|cx| {
            assert!(
                source_for_check.is_asset_cached(cx),
                "shared image still held by another caller must not be dropped early"
            );
        });

        let check_copy = Arc::clone(&shared);
        retire_image(shared);
        drop(source_for_check);
        let probe = ImageSource::Image(Arc::clone(&check_copy));
        drop(check_copy);
        let probe_id = match &probe {
            ImageSource::Image(img) => Arc::new(Image {
                id: img.id,
                format: img.format,
                bytes: img.bytes.clone(),
            }),
            _ => unreachable!(),
        };
        drop(probe);
        window
            .update(cx, |_, window, cx| {
                drain_retired(window, cx);
            })
            .unwrap();
        cx.read(|cx| {
            assert!(
                !ImageSource::Image(probe_id).is_asset_cached(cx),
                "unshared retired image must be removed from loading_assets"
            );
        });
    }
}
