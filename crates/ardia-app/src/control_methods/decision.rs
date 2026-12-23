#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decision {
    Run,
    ChangesEngine,
    LeftOutSetting,
    Control,
    NeedsArgument,
    NeedsPerson,
}

impl Decision {
    pub(super) fn refusal(self) -> &'static str {
        match self {
            Decision::Run => "",
            Decision::ChangesEngine => "changes which engine shows a page",
            Decision::LeftOutSetting => "changes a setting config files can't set",
            Decision::Control => "touches control itself",
            Decision::NeedsArgument => "needs an argument the socket doesn't pass",
            Decision::NeedsPerson => "needs the person to finish it",
        }
    }
}
