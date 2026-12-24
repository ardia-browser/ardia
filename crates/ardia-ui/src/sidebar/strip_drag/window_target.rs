use super::{CrossDrag, WindowId};

pub(super) fn over<'a>(
    c: &'a CrossDrag,
    point: (f32, f32),
    order: &[WindowId],
) -> Option<&'a WindowId> {
    let covers = |id: &&WindowId| {
        !c.hidden_windows.contains(*id)
            && c.windows.get(*id).is_some_and(|rect| rect.contains(point))
    };
    if let Some(source) = c.from.as_ref().filter(covers) {
        return c.above_source.iter().find(covers).or(Some(source));
    }
    c.windows
        .iter()
        .filter(|(id, rect)| !c.hidden_windows.contains(*id) && rect.contains(point))
        .map(|(id, _)| id)
        .min_by_key(|id| {
            let priority = order.iter().position(|window| window == *id);
            (
                !c.floating_windows.contains(*id),
                priority.unwrap_or(usize::MAX),
                *id,
            )
        })
}
