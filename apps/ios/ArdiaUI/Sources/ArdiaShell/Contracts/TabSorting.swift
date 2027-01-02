import SwiftUI

nonisolated public enum TabSortKey: Hashable, Sendable {
  case site
  case title
}

nonisolated public struct TabSortPlan: Hashable, Sendable {
  public var shown: [String]
  public var order: [String]
  public var was: [String]
  public var stored: [String]
  public var homes: [String]
  public var count: Int

  public init(shown: [String], order: [String], was: [String], stored: [String], homes: [String], count: Int) {
    self.shown = shown
    self.order = order
    self.was = was
    self.stored = stored
    self.homes = homes
    self.count = count
  }
}

nonisolated public enum TabSortCopy {
  public static let sortTabs = String(localized: "Sort Tabs")
  public static let bySite = String(localized: "By Site")
  public static let byTitle = String(localized: "By Title")
  public static let alreadySorted = String(localized: "Already Sorted")
  public static let sortFailed = String(localized: "Couldn’t Sort Tabs")
  public static let symbol = "arrow.up.arrow.down"

  public static func sorted(_ count: Int) -> String {
    count == 1 ? String(localized: "Sorted 1 Tab") : String(localized: "Sorted \(count) Tabs")
  }
}

public struct SortTabsMenu: View {
  private let onSort: (TabSortKey) -> Void

  public init(onSort: @escaping (TabSortKey) -> Void) {
    self.onSort = onSort
  }

  public var body: some View {
    Menu {
      Button(TabSortCopy.bySite, systemImage: "globe") { onSort(.site) }
      Button(TabSortCopy.byTitle, systemImage: "textformat.size") { onSort(.title) }
    } label: {
      Label(TabSortCopy.sortTabs, systemImage: TabSortCopy.symbol)
    }
    .menuOrder(.fixed)
  }
}
