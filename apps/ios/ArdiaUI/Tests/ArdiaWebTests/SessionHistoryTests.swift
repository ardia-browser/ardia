import Foundation
import Testing
@testable import ArdiaWeb

@Suite struct SessionHistoryTests {
  @Test func everySubsetOfBackAndForwardPreservesTheDisplayedEntry() throws {
    let urls = (0..<5).map { "https://example.com/\($0)" }
    for shown in urls.indices {
      let entries = urls.map { ["SessionHistoryEntryURL": $0] }
      let history: [String: Any] = ["SessionHistoryEntries": entries, "SessionHistoryCurrentIndex": shown]
      let root: [String: Any] = ["SessionHistory": history, "ProvisionalURL": urls[0]]
      let data = Data([0, 0, 0, 2]) + (try PropertyListSerialization.data(fromPropertyList: root, format: .binary, options: 0))
      for mask in 0..<32 {
        let removed = Set(urls.indices.filter { mask & (1 << $0) != 0 }.map { urls[$0] })
        let kept = urls.filter { $0 == urls[shown] || !removed.contains($0) }
        let result = try #require(SessionHistory.trimming(data) { removed.contains($1) })
        #expect(result.prefix(4) == data.prefix(4))
        let value = try PropertyListSerialization.propertyList(from: result.dropFirst(4), format: nil)
        let saved = try #require(value as? [String: Any])
        let list = try #require(saved["SessionHistory"] as? [String: Any])
        let pages = try #require(list["SessionHistoryEntries"] as? [[String: String]])
        #expect(pages.compactMap { $0["SessionHistoryEntryURL"] } == kept)
        #expect(list["SessionHistoryCurrentIndex"] as? Int == kept.firstIndex(of: urls[shown]))
        #expect((saved["ProvisionalURL"] == nil) == removed.contains(urls[0]))
      }
    }
    #expect(SessionHistory.trimming(Data([0, 0, 0, 2, 3])) { _, _ in false } == nil)
  }

  @Test func aSavedRedirectKeepsItsMarkerWhenItsHistoryIsTrimmed() throws {
    let entries = ["https://example.com/gone", "https://example.com/kept"].map { ["SessionHistoryEntryURL": $0] }
    let history: [String: Any] = ["SessionHistoryEntries": entries, "SessionHistoryCurrentIndex": 1]
    let state = Data([0, 0, 0, 2]) + (try PropertyListSerialization.data(fromPropertyList: ["SessionHistory": history], format: .binary, options: 0))
    let marked = Data("Ardia.currentItem.1\0".utf8) + state
    #expect(SessionHistory.trimming(marked) { _, _ in false } == marked)
    let trimmed = try #require(SessionHistory.trimming(marked) { $1.hasSuffix("gone") })
    let restored = StoppedLoad.restoration(of: trimmed)
    #expect(restored.useCurrentItem)
    #expect(restored.state == SessionHistory.trimming(state) { $1.hasSuffix("gone") })
  }

  @Test func aTrimNeverReplacesANewerSave() async throws {
    let folder = FileManager.default.temporaryDirectory.appending(path: UUID().uuidString, directoryHint: .isDirectory)
    defer { try? FileManager.default.removeItem(at: folder) }
    let store = SessionStateStore(directory: folder)
    for isWritten in [false, true] {
      store.save(Data([1]), for: "tab")
      let read = store.version(of: "tab")
      store.save(Data([2]), for: "tab")
      if isWritten { await store.flushed() }
      #expect(!store.replace(Data([0]), for: "tab", ifStill: read))
      #expect(await store.load("tab") == Data([2]))
      #expect(store.replace(Data([3]), for: "tab", ifStill: store.version(of: "tab")))
      #expect(await store.load("tab") == Data([3]))
      #expect(store.replace(nil, for: "tab", ifStill: store.version(of: "tab")))
      await store.flushed()
      #expect(await store.load("tab") == nil)
    }
  }
}
