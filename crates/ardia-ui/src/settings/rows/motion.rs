use super::{Control, Options, Pane, Row, row};

const CHOICES: Options = &[("system", "Match System"), ("on", "On"), ("off", "Off")];

pub(super) const REDUCE_MOTION: Row = row(
    "appearance.reduceMotion",
    Pane::Appearance,
    "Look",
    "Reduce motion",
    Control::Popup("reduceMotion", CHOICES),
)
.says("On makes tabs, highlights and the sidebar change at once, without sliding or fading.")
.keys("animation animations motion reduced motion accessibility a11y instant slide fade");
