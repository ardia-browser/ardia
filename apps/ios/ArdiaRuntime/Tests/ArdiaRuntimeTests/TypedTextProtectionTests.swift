import ArdiaCoreKit
import ArdiaShell
@testable import ArdiaWeb
import Foundation
import Testing
@testable import ArdiaRuntime

@Suite("Typed text protects tabs in auto-archive and duplicate cleanup", .timeLimit(.minutes(1)))
struct TypedTextProtectionTests {
  private static let frame = String(repeating: "c", count: 32)

  @Test("Auto-archive and close duplicates keep tabs with typed text open")
  func autoArchiveAndDuplicatesKeepTypedTextTabsOpen() async throws {
    let scratch = try Scratch()
    defer { scratch.remove() }
    let (runtime, _) = await scratch.openRuntime()
    let client = try #require(runtime.client)
    let model = AppModel(core: runtime)
    let web = WebSession(
      snapshots: TabSnapshotStore(directory: nil),
      downloads: DownloadCenter(directory: nil),
      sessions: SessionStateStore(directory: nil)
    )
    defer { web.closeAllPages() }
    let source = LiveDeckSource(runtime: runtime, model: model, tabsInUse: { web.tabIDsInUse }, wallClockMs: { 400 * 86_400_000 })
    let open = { (url: String, now: Int64) throws -> String in
      try #require(try runtime.apply(.open(url: url, isPrivate: false, fromAnotherApp: false), nowMs: now).selectedId)
    }

    let draftID = try open("https://form.example/", 1)
    let duplicateCleanID = try open("https://form.example/", 2)
    let idleID = try open("https://idle.example/", 3)
    let selectedID = try open("https://selected.example/", 4)
    model.refreshTabs()

    let draftCore = try #require(model.tabs.tabs.first { $0.id == draftID })
    let draftWebTab = web.show(draftCore)
    draftWebTab.applyTypedTextReport(.state(frame: Self.frame, isDirty: true), isMainFrame: true)
    #expect(web.tabIDsInUse.contains(draftID))

    #expect(source.duplicateTabIDs() == [duplicateCleanID])
    #expect(source.closeDuplicates() == [duplicateCleanID])
    #expect(model.tabs.tabs.contains { $0.id == draftID })

    try client.settings.set(key: .autoArchiveInterval, value: .text("week"))
    #expect(source.archiveInactiveTabs())
    #expect(Set(model.tabs.tabs.map(\.id)) == [draftID, selectedID])
    #expect(!model.tabs.tabs.contains { $0.id == idleID })

    draftWebTab.applyTypedTextReport(.state(frame: Self.frame, isDirty: false), isMainFrame: true)
    #expect(!web.tabIDsInUse.contains(draftID))
    #expect(source.archiveInactiveTabs())
    #expect(Set(model.tabs.tabs.map(\.id)) == [selectedID])
    await runtime.close()
  }
}
