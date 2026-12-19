use super::*;

type PageDetailsVerdict = (Weak<BrowserState>, Weak<BrowserState>, bool);

thread_local! {
    static PAGE_DETAILS_ONLY: RefCell<Option<PageDetailsVerdict>> = const { RefCell::new(None) };
}

pub(crate) fn page_details_only(before: &Arc<BrowserState>, after: &Arc<BrowserState>) -> bool {
    if Arc::ptr_eq(before, after) {
        return true;
    }
    let known = PAGE_DETAILS_ONLY.with_borrow(|verdict| {
        verdict.as_ref().and_then(|(old, new, same)| {
            (old.as_ptr() == Arc::as_ptr(before) && new.as_ptr() == Arc::as_ptr(after))
                .then_some(*same)
        })
    });
    if let Some(same) = known {
        return same;
    }
    let same = before.same_apart_from_library_and_tabs(after)
        && before.tabs_differ_only_in_page_details(after);
    PAGE_DETAILS_ONLY.with_borrow_mut(|verdict| {
        *verdict = Some((Arc::downgrade(before), Arc::downgrade(after), same));
    });
    same
}
