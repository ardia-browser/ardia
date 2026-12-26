use super::*;

impl Tx<'_> {
    pub(in crate::actions) fn set_split_compact(
        &mut self,
        split: SplitId,
        compact: bool,
    ) -> Result<(), ActionError> {
        let view = self.require_split(&split)?;
        if view.compact == compact {
            return Ok(());
        }
        let view = SplitView {
            compact,
            ..(*view).clone()
        };
        self.replace_split(&split, Some(view));
        Ok(())
    }
}
