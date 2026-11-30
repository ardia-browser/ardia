import AppKit

final class MouseShortcuts {
  static let shared = MouseShortcuts()
  static let sidebarIdentifier = "ardia.sidebar"

  private var table = MouseShortcutTable()
  private var monitor: Any?
  private var heldButtons = Set<Int>()
  private(set) var installs = 0

  var isInstalled: Bool { monitor != nil }

  func update(_ bindings: [String: [String]], sidebarSpaceNavigation: Bool = false) {
    table = MouseShortcutTable(bindings, sidebarSpaceNavigation: sidebarSpaceNavigation)
    if table.isEmpty { uninstallWhenReleased() } else { install() }
  }

  static func browserWindowId(of window: NSWindow?) -> String? {
    guard WindowManager.shared.kind(of: window)?.isBrowser == true else { return nil }
    return WindowManager.shared.id(of: window)
  }

  static func bindable(_ item: NSMenuItem) -> CommandItem? {
    guard let item = item as? CommandItem, item.command != "tabSwitcher" else { return nil }
    return item
  }

  static func isOverSidebar(_ event: NSEvent, in window: NSWindow) -> Bool {
    guard NSApp.modalWindow == nil, window.attachedSheet == nil, !MenusModule.isMenuOpen else { return false }
    guard let root = window.contentView?.superview ?? window.contentView,
      var view = root.hitTest(event.locationInWindow)
    else { return false }
    while true {
      if view is OutsidePressArea || view is NSText || view is NSTextField { return false }
      if view.accessibilityIdentifier() == Self.sidebarIdentifier { return true }
      guard let parent = view.superview else { return false }
      view = parent
    }
  }

  private func install() {
    guard monitor == nil else { return }
    installs += 1
    monitor = NSEvent.addLocalMonitorForEvents(matching: [.otherMouseDown, .otherMouseDragged, .otherMouseUp]) { [weak self] event in
      guard let self else { return event }
      return self.filter(event)
    }
  }

  private func uninstallWhenReleased() {
    guard heldButtons.isEmpty, let monitor else { return }
    NSEvent.removeMonitor(monitor)
    self.monitor = nil
  }

  private func filter(_ event: NSEvent) -> NSEvent? {
    let button = event.buttonNumber
    guard event.type == .otherMouseDown else {
      guard heldButtons.contains(button) else { return event }
      if event.type == .otherMouseUp {
        heldButtons.remove(button)
        if table.isEmpty { uninstallWhenReleased() }
      }
      return nil
    }
    heldButtons.remove(button)
    guard !ShortcutRecorder.shared.isRecording,
      let window = event.window, let windowId = MouseShortcuts.browserWindowId(of: window),
      let match = table.match(button: button, modifierFlags: event.modifierFlags.rawValue, overSidebar: { Self.isOverSidebar(event, in: window) }),
      let item = MainMenu.commandItem(shortcutId: match.commandId)
    else { return event }
    heldButtons.insert(button)
    if window !== NSApp.keyWindow || MenuTarget.shared.validateMenuItem(item) {
      let mouseButton = match.source == .custom ? MouseShortcutTable.telemetryNames[button] : nil
      let sidebarMouseButton = match.source == .sidebarNavigation ? MouseShortcutTable.sidebarTelemetryNames[button] : nil
      MenuTarget.shared.perform(item, in: window, windowId: windowId, mouseButton: mouseButton, sidebarMouseButton: sidebarMouseButton)
    }
    return nil
  }
}
