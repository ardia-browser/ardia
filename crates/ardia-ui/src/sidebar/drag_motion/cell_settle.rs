use super::with_settle;

pub fn tile_cells_moving(window: &str) -> bool {
    with_settle(window, |settle, now| {
        settle.tile_cells_until.is_some_and(|until| now < until)
    })
    .unwrap_or(false)
}
