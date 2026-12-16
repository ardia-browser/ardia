use super::*;

pub fn row_rect(window: &str, tab: &TabId) -> Option<(f32, f32, f32)> {
    let now_pass = pass(window);
    PLACES.with(|places| {
        let places = places.borrow();
        let place = places.get(&(window.to_owned(), tab.clone()))?;
        if place.pass == 0 || place.pass + 1 < now_pass {
            return None;
        }
        Some((place.drawn_top(), place.drawn_left(), place.width))
    })
}

pub fn row_rest(window: &str, tab: &TabId) -> Option<(f32, f32, f32)> {
    let now_pass = pass(window);
    PLACES.with(|places| {
        let places = places.borrow();
        let place = places.get(&(window.to_owned(), tab.clone()))?;
        if place.pass == 0 || place.pass + 1 < now_pass {
            return None;
        }
        Some((place.top, place.left, place.width))
    })
}

pub(in crate::sidebar) fn row_at(
    window: &str,
    pointer: Point<Pixels>,
    height: Pixels,
    accepts: impl Fn(&TabId) -> bool,
) -> Option<(TabId, Bounds<Pixels>)> {
    let current = pass(window);
    PLACES.with(|places| {
        places.borrow().iter().find_map(|((key, tab), place)| {
            if key != window || place.pass == 0 || place.pass != current {
                return None;
            }
            let row = Bounds::new(
                point(Pixels::from(place.left), Pixels::from(place.drawn_top())),
                gpui::size(Pixels::from(place.width), height),
            );
            (row.contains(&pointer) && accepts(tab)).then(|| (tab.clone(), row))
        })
    })
}
