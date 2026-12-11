#if canImport(UIKit)
import ArdiaShell
import ArdiaWeb
import Foundation

struct BarTabs: Hashable {
  static let empty = BarTabs(.empty)

  let revision: UInt64
  let regular: [CoreTab]
  let incognito: [CoreTab]
  let faces: [TabStackGlyph.Face]
  private let recent: [RecentTab]

  init(_ snapshot: CoreTabsSnapshot) {
    revision = snapshot.revision
    regular = snapshot.tabs.filter { !$0.isPrivate }
    incognito = snapshot.tabs.filter(\.isPrivate)
    let byRecency = snapshot.tabs.sorted { $0.lastActiveMs > $1.lastActiveMs }
    faces = byRecency.prefix(2).reversed().map { TabStackGlyph.Face(id: $0.id, isPrivate: $0.isPrivate) }
    recent = byRecency.prefix(9).map { core in
      let host = NavigationPolicy.pageLink(core.url)?.host() ?? ""
      let title = !core.title.isEmpty ? core.title : (!host.isEmpty ? host : String(localized: "New Tab"))
      return RecentTab(id: core.id, title: title, isPrivate: core.isPrivate)
    }
  }

  func line(isPrivate: Bool) -> [CoreTab] {
    isPrivate ? incognito : regular
  }

  func recentTabs(excluding id: String) -> [RecentTab] {
    Array(recent.filter { $0.id != id }.prefix(8))
  }
}
#endif
