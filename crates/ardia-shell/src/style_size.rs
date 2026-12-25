use gpui::{BoxShadow, SharedString, StyleRefinement, TextOverflow};

pub fn refinement_heap_bytes(refinement: &StyleRefinement) -> usize {
    let shadows = refinement.box_shadow.as_ref().map_or(0, |layers| {
        layers.capacity() * std::mem::size_of::<BoxShadow>()
    });
    let overflow = match &refinement.text.text_overflow {
        Some(
            TextOverflow::Truncate(marker)
            | TextOverflow::TruncateStart(marker)
            | TextOverflow::TruncateMiddle(marker),
        ) => shared_string_heap_bytes(marker),
        None => 0,
    };
    let family = refinement
        .text
        .font_family
        .as_ref()
        .map_or(0, shared_string_heap_bytes);
    shadows + overflow + family
}

pub fn shared_string_heap_bytes(text: &SharedString) -> usize {
    text.len() + 2 * std::mem::size_of::<usize>()
}
