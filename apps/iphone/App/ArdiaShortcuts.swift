import AppIntents
import ArdiaSystem

nonisolated struct ArdiaShortcuts: AppShortcutsProvider {
  static let shortcutTileColor: ShortcutTileColor = .navy

  static func refresh() {
    updateAppShortcutParameters()
  }

  static var appShortcuts: [AppShortcut] {
    AppShortcut(
      intent: SearchWithArdiaIntent(),
      phrases: [
        "Search with \(.applicationName)",
        "Start a Search with \(.applicationName)",
        "Search the web with \(.applicationName)",
      ],
      shortTitle: "Search",
      systemImageName: "magnifyingglass"
    )
    AppShortcut(
      intent: VoiceSearchIntent(),
      phrases: [
        "Voice Search with \(.applicationName)",
        "Start a Voice Search with \(.applicationName)",
      ],
      shortTitle: "Voice Search",
      systemImageName: "waveform.badge.magnifyingglass"
    )
    AppShortcut(
      intent: OpenMacTabsIntent(),
      phrases: [
        "Show my synced tabs in \(.applicationName)",
        "Open my synced tabs in \(.applicationName)",
      ],
      shortTitle: "Synced Tabs",
      systemImageName: "laptopcomputer"
    )
    AppShortcut(
      intent: OpenTabIntent(),
      phrases: [
        "Open \(\.$target) in \(.applicationName)",
        "Switch to \(\.$target) in \(.applicationName)",
      ],
      shortTitle: "Open Tab",
      systemImageName: "square.on.square"
    )
    AppShortcut(
      intent: NewIncognitoTabIntent(),
      phrases: [
        "Open an Incognito tab in \(.applicationName)",
        "New Incognito tab in \(.applicationName)",
      ],
      shortTitle: "Incognito Tab",
      systemImageName: "eyes"
    )
  }
}
