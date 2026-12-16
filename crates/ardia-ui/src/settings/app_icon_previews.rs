use std::cell::RefCell;
use std::rc::Rc;

use crate::host::{AppIconChoice, UiHost};

#[derive(Default)]
pub(crate) struct AppIconPreviews(RefCell<Option<(u64, Rc<[AppIconChoice]>)>>);

impl AppIconPreviews {
    pub(crate) fn from_host(&self, host: &dyn UiHost) -> Rc<[AppIconChoice]> {
        let stamp = host.app_icon_preview_stamp();
        let mut cached = self.0.borrow_mut();
        if let Some((made_for, choices)) = cached.as_ref()
            && *made_for == stamp
        {
            return Rc::clone(choices);
        }
        let choices: Rc<[AppIconChoice]> = host.app_icons().into();
        *cached = Some((stamp, Rc::clone(&choices)));
        choices
    }
}
