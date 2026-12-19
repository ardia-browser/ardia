#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BoostCase {
    #[default]
    None,
    Lower,
    Upper,
    Title,
}

impl BoostCase {
    pub const ALL: [BoostCase; 4] = [
        BoostCase::None,
        BoostCase::Lower,
        BoostCase::Upper,
        BoostCase::Title,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            BoostCase::None => "none",
            BoostCase::Lower => "lower",
            BoostCase::Upper => "upper",
            BoostCase::Title => "title",
        }
    }

    pub fn parse(text: &str) -> Option<BoostCase> {
        Self::ALL.into_iter().find(|case| case.as_str() == text)
    }

    pub fn transform(self) -> Option<&'static str> {
        match self {
            BoostCase::None => None,
            BoostCase::Lower => Some("lowercase"),
            BoostCase::Upper => Some("uppercase"),
            BoostCase::Title => Some("capitalize"),
        }
    }
}
