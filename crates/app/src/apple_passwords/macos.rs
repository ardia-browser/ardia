use engine::EngineTabId;
use objc2::{ClassType, MainThreadMarker, MainThreadOnly, sel};
use objc2_app_kit::{NSApplication, NSMenuItem, NSView};
use objc2_foundation::NSString;
use state::TabId;
use state::windows::ToastKind;
use ui::UiHost;

use crate::AppCoordinator;

pub(crate) fn open(app: &AppCoordinator, tab: &TabId, live: Option<EngineTabId>) {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let page = match live {
        Some(id) if app.page_editing_text(tab) == Some(true) => app.held_page_view(id),
        Some(_) => None,
        None => crate::webkit::page::view(tab),
    };
    let Some(handle) = page else { return };
    let page = unsafe { &*handle.as_ptr().cast::<NSView>() };
    let Some(window) = page.window().filter(|w| w.isKeyWindow() && w.isVisible()) else {
        return;
    };
    let Some(responder) = window.firstResponder() else {
        return;
    };
    let Some(editor) = responder.downcast_ref::<NSView>() else {
        return;
    };
    if !editor.isDescendantOf(page)
        || editor.isHiddenOrHasHiddenAncestor()
        || (live.is_none() && editor.inputContext().is_none())
    {
        return;
    }
    let action = sel!(_handleInsertFromPasswordsCommand:);
    let application = NSApplication::sharedApplication(mtm);
    let sent = NSApplication::class().instance_method(action).is_some()
        && unsafe {
            let item = NSMenuItem::initWithTitle_action_keyEquivalent(
                NSMenuItem::alloc(mtm),
                &NSString::from_str("AutoFill"),
                Some(action),
                &NSString::from_str(""),
            );
            application.sendAction_to_from(action, None, Some(&item))
        };
    if !sent {
        app.show_page_command_toast(tab, "macOS couldn’t open Passwords.", ToastKind::Error);
    }
}
