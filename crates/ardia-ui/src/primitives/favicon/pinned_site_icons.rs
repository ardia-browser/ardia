use std::cell::RefCell;
use std::sync::Arc;

use ardia_state::tabs::PinnedFavicon;

use super::{BoundedLru, Favicon, MAX_TAB_FAVICONS, MAX_TAB_FAVICONS_BYTES, favicon_of};

struct PinnedSiteIcon {
    pinned: Arc<PinnedFavicon>,
    left_on: Option<String>,
}

thread_local! {
    static PINNED_SITE_ICONS: RefCell<BoundedLru<ardia_state::TabId, PinnedSiteIcon>> =
        RefCell::new(BoundedLru::with_max_bytes(
            MAX_TAB_FAVICONS,
            MAX_TAB_FAVICONS_BYTES,
        ));
}

#[derive(Clone, Debug, PartialEq)]
pub struct PinnedFace {
    pub favicon: Favicon,
    pub page: String,
    pub icon: String,
}

fn keep_pinned_site_icon(tab: &ardia_state::TabId, known: PinnedSiteIcon) {
    let bytes = std::mem::size_of::<PinnedSiteIcon>()
        + tab.as_str().len()
        + std::mem::size_of::<PinnedFavicon>()
        + known.pinned.host.len()
        + known.pinned.icon.len()
        + known.left_on.as_ref().map_or(0, String::len);
    PINNED_SITE_ICONS.with(|memo| {
        memo.borrow_mut().insert_sized(tab.clone(), known, bytes);
    });
}

pub fn pinned_tile_face(tab: &ardia_state::tabs::Tab) -> Option<PinnedFace> {
    if !ardia_state::pin_share::is_top_app(tab) {
        return None;
    }
    let pinned = tab.pinned_url.as_deref().filter(|url| !url.is_empty())?;
    let home = ardia_state::omnibox::url::host_of(pinned);
    if home.is_empty() || tab.url.is_empty() {
        return None;
    }
    let shown = tab
        .favicon
        .as_deref()
        .map(str::trim)
        .filter(|icon| !icon.is_empty());
    let Some(known) = tab
        .pinned_favicon
        .as_ref()
        .filter(|known| known.host == home)
    else {
        PINNED_SITE_ICONS.with_borrow_mut(|memo| memo.remove(&tab.id));
        return None;
    };
    let away = ardia_state::omnibox::url::host_of(&tab.url) != home;
    let left_on = shown.filter(|_| away);
    let changed = PINNED_SITE_ICONS.with_borrow_mut(|memo| {
        memo.get(&tab.id)
            .is_none_or(|last| last.pinned != *known || last.left_on.as_deref() != left_on)
    });
    if changed {
        if left_on.is_some_and(|icon| icon != known.icon) {
            ardia_telemetry::counts::count("top_app_pinned_icons_kept");
        }
        keep_pinned_site_icon(
            &tab.id,
            PinnedSiteIcon {
                pinned: Arc::clone(known),
                left_on: left_on.map(str::to_owned),
            },
        );
    }
    (away || shown != Some(known.icon.as_str())).then(|| PinnedFace {
        favicon: favicon_of(pinned, Some(&known.icon), tab.custom_icon.as_deref(), ""),
        page: pinned.to_owned(),
        icon: known.icon.clone(),
    })
}

pub(crate) fn pinned_site_mark(
    tab: &str,
    pinned: &str,
    url: &str,
    shown: Option<&str>,
    custom_icon: Option<&str>,
) -> Option<Favicon> {
    let home = ardia_state::omnibox::url::host_of(pinned);
    if home.is_empty() || url.is_empty() {
        return None;
    }
    let shown = shown.map(str::trim).filter(|icon| !icon.is_empty());
    PINNED_SITE_ICONS.with(|memo| {
        let memo = memo.borrow();
        let known = &memo.entries.get(tab)?.value.pinned;
        if known.host != home
            || (shown == Some(known.icon.as_str())
                && ardia_state::omnibox::url::host_of(url) == home)
        {
            return None;
        }
        Some(favicon_of(pinned, Some(&known.icon), custom_icon, ""))
    })
}
