use gpui::Corners;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WindowCorner {
    pub current: f32,
    pub windowed: f32,
    pub edges: Corners<f32>,
}

impl WindowCorner {
    pub const fn same(radius: f32) -> Self {
        WindowCorner {
            current: radius,
            windowed: radius,
            edges: Corners {
                top_left: radius,
                top_right: radius,
                bottom_right: radius,
                bottom_left: radius,
            },
        }
    }

    pub const fn square_from(windowed: f32) -> Self {
        WindowCorner {
            current: 0.0,
            windowed,
            edges: Corners {
                top_left: 0.0,
                top_right: 0.0,
                bottom_right: 0.0,
                bottom_left: 0.0,
            },
        }
    }
}
