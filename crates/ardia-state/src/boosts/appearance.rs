#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BoostAppearance {
    Light,
    Dark,
}

impl BoostAppearance {
    pub fn as_str(self) -> &'static str {
        match self {
            BoostAppearance::Light => "light",
            BoostAppearance::Dark => "dark",
        }
    }

    pub fn parse(text: &str) -> Option<BoostAppearance> {
        match text {
            "light" => Some(BoostAppearance::Light),
            "dark" => Some(BoostAppearance::Dark),
            _ => None,
        }
    }
}
