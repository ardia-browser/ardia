import ArdiaShell
import SwiftUI

nonisolated public enum BrowserKeyCommand: Hashable, Sendable, Identifiable {
  case newTab
  case newIncognitoTab
  case openLocation
  case closeTab
  case reopenClosedTab
  case reload
  case find
  case back
  case forward
  case showTab(Int)
  case showAllTabs
  case nextTab
  case previousTab
  case addBookmark
  case reader(isShown: Bool)
  case zoomIn
  case zoomOut
  case actualSize
  case settings
  case stop
  case showLibrary(LibrarySection)

  public static let tabNumbers = Array(1...9)

  public static let all: [BrowserKeyCommand] =
    [
      .newTab, .newIncognitoTab, .openLocation, .closeTab, .reopenClosedTab, .reload, .find, .back, .forward, .showAllTabs,
      .nextTab, .previousTab, .addBookmark, .reader(isShown: false), .zoomIn, .zoomOut, .actualSize, .settings, .stop,
      .showLibrary(.history), .showLibrary(.bookmarks), .showLibrary(.readingList), .showLibrary(.downloads),
    ] + tabNumbers.map(BrowserKeyCommand.showTab)

  public var id: String {
    switch self {
    case .reader: "reader"
    case .showLibrary(let section): "library-" + section.rawValue
    default: title
    }
  }

  public var title: String {
    switch self {
    case .newTab: String(localized: "New Tab")
    case .newIncognitoTab: String(localized: "New Incognito Tab")
    case .openLocation: String(localized: "Open Location")
    case .closeTab: String(localized: "Close Tab")
    case .reopenClosedTab: String(localized: "Reopen Closed Tab")
    case .reload: String(localized: "Reload Page")
    case .find: String(localized: "Find on Page")
    case .back: String(localized: "Back")
    case .forward: String(localized: "Forward")
    case .showTab(let number): number >= 9 ? String(localized: "Show Last Tab") : String(localized: "Show Tab \(number)")
    case .showAllTabs: String(localized: "Show All Tabs")
    case .nextTab: String(localized: "Show Next Tab")
    case .previousTab: String(localized: "Show Previous Tab")
    case .addBookmark: String(localized: "Add Bookmark")
    case .reader(let isShown): isShown ? String(localized: "Hide Reader") : String(localized: "Show Reader")
    case .zoomIn: String(localized: "Zoom In")
    case .zoomOut: String(localized: "Zoom Out")
    case .actualSize: String(localized: "Actual Size")
    case .settings: String(localized: "Settings")
    case .stop: String(localized: "Stop")
    case .showLibrary(.history): String(localized: "Show History")
    case .showLibrary(.bookmarks): String(localized: "Show Bookmarks")
    case .showLibrary(.readingList): String(localized: "Show Reading List")
    case .showLibrary(.downloads): String(localized: "Show Downloads")
    }
  }

  public var key: KeyEquivalent {
    switch self {
    case .newTab: "t"
    case .newIncognitoTab: "n"
    case .openLocation: "l"
    case .closeTab: "w"
    case .reopenClosedTab: "t"
    case .reload: "r"
    case .find: "f"
    case .back: "["
    case .forward: "]"
    case .showTab(let number): KeyEquivalent(Character(String(min(max(number, 1), 9))))
    case .showAllTabs: "\\"
    case .nextTab: "]"
    case .previousTab: "["
    case .addBookmark: "d"
    case .reader: "r"
    case .zoomIn: "+"
    case .zoomOut: "-"
    case .actualSize: "0"
    case .settings: ","
    case .stop: "."
    case .showLibrary(.history): "y"
    case .showLibrary(.bookmarks): "b"
    case .showLibrary(.readingList): "2"
    case .showLibrary(.downloads): "l"
    }
  }

  public var modifiers: EventModifiers {
    switch self {
    case .newIncognitoTab, .reopenClosedTab, .showAllTabs, .nextTab, .previousTab, .reader: [.command, .shift]
    case .showLibrary(.bookmarks), .showLibrary(.downloads): [.command, .option]
    case .showLibrary(.readingList): [.command, .control]
    default: .command
    }
  }
}
