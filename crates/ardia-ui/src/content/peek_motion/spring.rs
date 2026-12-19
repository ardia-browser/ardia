use super::*;

pub fn open_spring() -> (f64, f64) {
    ardia_theme::layout::link_peek::open_spring()
        .map_or((SCRIM_RESPONSE, 1.0), |s| (s.response, s.damping_ratio))
}

pub fn close_spring() -> (f64, f64) {
    ardia_theme::layout::link_peek::close_spring()
        .map_or((CLOSE_RESPONSE, 1.0), |s| (s.response, s.damping_ratio))
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PeekSpring {
    pub value: f64,
    pub velocity: f64,
    pub target: f64,
    pub response: f64,
    pub damping: f64,
}

impl PeekSpring {
    pub const fn new(value: f64, response: f64) -> Self {
        PeekSpring {
            value,
            velocity: 0.0,
            target: value,
            response,
            damping: 1.0,
        }
    }

    pub fn aim(&mut self, target: f64, response: Option<f64>) {
        self.target = target;
        if let Some(response) = response {
            self.response = response;
            self.damping = 1.0;
        }
    }

    pub fn aim_spring(&mut self, target: f64, response: f64, damping: f64) {
        self.target = target;
        self.response = response;
        self.damping = damping;
    }

    pub fn jump(&mut self, value: f64) {
        self.value = value;
        self.target = value;
        self.velocity = 0.0;
    }

    pub fn step(&mut self, dt: f64) {
        if dt <= 0.0 || self.response <= 0.0 {
            return;
        }
        let w = 2.0 * std::f64::consts::PI / ardia_theme::plugin_style::response(self.response);
        let d0 = self.value - self.target;
        let v0 = self.velocity;
        let zeta = self.damping;
        if !(zeta.is_finite() && zeta > 0.0 && zeta < 1.0) {
            let decay = (-w * dt).exp();
            let d = (d0 + (v0 + w * d0) * dt) * decay;
            self.velocity = (v0 - w * (v0 + w * d0) * dt) * decay;
            self.value = self.target + d;
            return;
        }
        let wd = w * (1.0 - zeta * zeta).sqrt();
        let decay = (-zeta * w * dt).exp();
        let (sin, cos) = (wd * dt).sin_cos();
        let d = decay * (d0 * cos + (v0 + zeta * w * d0) / wd * sin);
        let v = decay * (v0 * cos - (w * w * d0 + zeta * w * v0) / wd * sin);
        if d0 != 0.0 && d * d0 <= 0.0 {
            self.value = self.target;
            self.velocity = 0.0;
            return;
        }
        self.value = self.target + d;
        self.velocity = v;
    }

    pub fn settled(&self, tolerance: f64) -> bool {
        (self.value - self.target).abs() <= tolerance && self.velocity.abs() <= tolerance * 20.0
    }
}
