use super::{
    AnyElement, Chrome, IntoElement, Styled, TabId, TileCell, folder_drop_ring, px, sidebar,
};
use ardia_theme::motion::Spring;
use gpui::{AnimationExt, ParentElement, SpringAnimation, SpringConfig, div};

#[derive(Clone, Copy)]
pub(super) struct CellMotion {
    pub(super) from_x: f32,
    pub(super) from_y: f32,
    pub(super) to_x: f32,
    pub(super) to_y: f32,
}

fn animate_cell<E>(element: E, identity: &str, motion: Option<CellMotion>) -> AnyElement
where
    E: AnimationExt + IntoElement + Styled + 'static,
{
    let Some(motion) = motion else {
        return element.into_any_element();
    };
    let spring = || {
        SpringConfig::new(
            Spring::REORDER.stiffness() as f32,
            Spring::REORDER.damping() as f32,
            1.0,
        )
    };
    element
        .with_spring(
            format!("pinned-cell-x:{identity}"),
            SpringAnimation::new(spring())
                .to(px(motion.to_x))
                .from(px(motion.from_x)),
            move |this, value| this.left(px(f32::from(value)) - px(motion.to_x)),
        )
        .with_spring(
            format!("pinned-cell-y:{identity}"),
            SpringAnimation::new(spring())
                .to(px(motion.to_y))
                .from(px(motion.from_y)),
            move |this, value| {
                this.map_element(move |element| element.top(px(f32::from(value)) - px(motion.to_y)))
            },
        )
        .into_any_element()
}

fn same_cell(a: &TileCell, b: &TileCell) -> bool {
    match (a, b) {
        (TileCell::Tab(a), TileCell::Tab(b)) => a.id == b.id,
        (TileCell::Folder { folder: a, .. }, TileCell::Folder { folder: b, .. }) => a.id == b.id,
        _ => false,
    }
}

fn cell_identity(cell: &TileCell) -> String {
    match cell {
        TileCell::Tab(tab) => format!("tab:{}", tab.id.as_str()),
        TileCell::Folder { folder, .. } => format!("folder:{}", folder.id),
    }
}

pub(super) fn cell_motion(
    all: &[TileCell],
    cell: &TileCell,
    target: usize,
    columns: usize,
    width: f32,
) -> Option<CellMotion> {
    let source = all
        .iter()
        .position(|candidate| same_cell(candidate, cell))?;
    let gap = sidebar::PINNED_TILE_GAP;
    let pitch_x = width + gap;
    let pitch_y = sidebar::pinned_tile_height() + gap;
    let position = |slot: usize| {
        (
            (slot % columns) as f32 * pitch_x,
            (slot / columns) as f32 * pitch_y,
        )
    };
    let (from_x, from_y) = position(source);
    let (to_x, to_y) = position(target);
    Some(CellMotion {
        from_x,
        from_y,
        to_x,
        to_y,
    })
}

pub(super) fn render(
    c: &Chrome,
    cell: &TileCell,
    element: AnyElement,
    ring: Option<(TabId, f32)>,
    motion: Option<CellMotion>,
) -> AnyElement {
    let element = match ring {
        Some((head, shown)) => div()
            .relative()
            .flex_none()
            .child(folder_drop_ring(c, &head, shown))
            .child(element)
            .into_any_element(),
        None => element,
    };
    animate_cell(
        div().relative().flex_none().child(element),
        &cell_identity(cell),
        motion,
    )
}
