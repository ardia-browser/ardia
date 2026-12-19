import Foundation
import Testing
@testable import ArdiaLibrary

struct LibraryStoreTests {
  @Test func `archive interval defaults to one day`() {
    #expect(ArchiveInterval.default == .day)
    let store = LibraryStore(source: PreviewLibrarySource())
    #expect(store.interval == .day)
  }

  @Test func `changing the interval reaches the source`() {
    let source = PreviewLibrarySource()
    let store = LibraryStore(source: source)
    store.setInterval(.week)
    #expect(store.interval == .week)
    #expect(source.archiveInterval() == .week)
  }

  @Test func `archive search comes back as one untitled section and browsing groups by day`() async throws {
    let now = Date(timeIntervalSince1970: 1_765_000_000)
    var calendar = Calendar(identifier: .gregorian)
    calendar.timeZone = .gmt
    let source = PreviewLibrarySource(archived: [
      ArchivedTab(id: "a", url: "https://a.com", title: "A", host: "a.com", archivedAt: now),
      ArchivedTab(id: "b", url: "https://b.com", title: "B", host: "b.com", archivedAt: now.addingTimeInterval(-86_400)),
    ])
    let store = LibraryStore(source: source, now: { now }, calendar: calendar, locale: Locale(identifier: "en_US"))
    let found = try await store.archive(query: "a.com")
    #expect(found.map(\.title) == [""])
    #expect(found.first?.items.map(\.id) == ["a"])
    #expect(try await store.archive(query: "nothing").isEmpty)
    let days = try await store.archive(query: "")
    #expect(days.map(\.title) == ["Today", "Yesterday"])
    #expect(DaySections.removing(["a"], from: days).map(\.title) == ["Yesterday"])
  }

  @Test func `archive search matches title or url and deletes stick`() async throws {
    let now = Date()
    let source = PreviewLibrarySource(archived: [
      ArchivedTab(id: "a", url: "https://swift.org", title: "Swift", host: "swift.org", archivedAt: now),
      ArchivedTab(id: "b", url: "https://rust-lang.org", title: "Rust", host: "rust-lang.org", archivedAt: now.addingTimeInterval(-60)),
    ])
    #expect(try await source.archived(query: "rust").map(\.id) == ["b"])
    #expect(try await source.archived(query: "").map(\.id) == ["a", "b"])
    try await source.deleteArchived(ids: ["a"])
    #expect(try await source.archived(query: "").map(\.id) == ["b"])
    try await source.clearArchive()
    #expect(try await source.archived(query: "").isEmpty)
  }

  @Test func `devices collapse past eight links but not at nine`() {
    let links = (0..<12).map { SpaceLink(id: "\($0)", url: "https://x.com/\($0)", title: "\($0)", host: "x.com") }
    let many = SpaceDevice(id: "mac", name: "Mac", kind: .laptop, links: links)
    #expect(many.needsShowAll)
    #expect(many.shown(expanded: false).count == 8)
    #expect(many.shown(expanded: true).count == 12)
    let nine = SpaceDevice(id: "mac", name: "Mac", kind: .laptop, links: Array(links.prefix(9)))
    #expect(!nine.needsShowAll)
    #expect(nine.shown(expanded: false).count == 9)
  }
}
