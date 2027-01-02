use gpui::SharedString;

use super::FittedItem;
use crate::msg::Msg;
use crate::primitives::row_keys::row_keys;

pub(super) fn name_by_action(menu: &str, items: &mut [FittedItem], picks: &[Vec<Msg>]) {
    let actions: Vec<String> = picks.iter().map(|msgs| format!("{msgs:?}")).collect();
    for (item, key) in items.iter_mut().zip(row_keys(&actions)) {
        if item.id.is_empty() {
            item.id = SharedString::from(format!("{menu}:{key}"));
        }
    }
}
