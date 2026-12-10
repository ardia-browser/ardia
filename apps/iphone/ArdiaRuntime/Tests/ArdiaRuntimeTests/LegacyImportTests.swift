import ArdiaCoreKit
import ArdiaLibrary
import ArdiaRuntime
import ArdiaShell
import Foundation
import Testing

@Suite("One-time Expo browser.db import")
struct LegacyImportTests {
  @Test("No Expo database means nothing to import")
  func missing() async throws {
    let scratch = try Scratch()
    defer { scratch.remove() }
    let (runtime, report) = await scratch.openRuntime()
    #expect(report.legacy == .nothingToImport)
    await runtime.close()
  }

  @Test("A corrupt database is reported once and never retried")
  func corrupt() async throws {
    let scratch = try Scratch()
    defer { scratch.remove() }
    try scratch.writeLegacyBytes(Data("this is not a database at all, just text".utf8) + Data(repeating: 0xA5, count: 4096))
    let (runtime, report) = await scratch.openRuntime()
    #expect(report.legacy == .unreadable)
    #expect(runtime.tabsSnapshot().tabs.isEmpty)
    await runtime.close()
    let (again, second) = await scratch.openRuntime()
    #expect(second.legacy == .alreadyImported)
    await again.close()
    #expect(FileManager.default.fileExists(atPath: scratch.paths.legacyExpoDatabase.path(percentEncoded: false)))
  }

  @Test("A partial database imports the tables it has")
  func partial() async throws {
    let scratch = try Scratch()
    defer { scratch.remove() }
    try scratch.writeLegacy([
      "PRAGMA user_version = 2",
      "CREATE TABLE visits (id INTEGER PRIMARY KEY, url TEXT, title TEXT, visitedAt INTEGER, profileSyncId TEXT, transition TEXT)",
      "INSERT INTO visits (url, title, visitedAt, transition) VALUES ('https://example.com/', 'Example', \(Date().unixMilliseconds - 60_000), 'typed')",
      "INSERT INTO visits (url, title, visitedAt, transition) VALUES ('javascript:alert(1)', 'Bad', 1, 'typed')",
      "CREATE TABLE preferences (key TEXT PRIMARY KEY, value TEXT)",
      "INSERT INTO preferences VALUES ('tabs.autoArchiveInterval', 'day')",
    ])
    let (runtime, report) = await scratch.openRuntime()
    guard case .imported(_, let visits, let settings) = report.legacy else {
      Issue.record("expected an import, got \(report.legacy)")
      await runtime.close()
      return
    }
    #expect(visits == 1)
    #expect(settings == 1)
    let library = LiveLibrarySource(runtime: runtime, downloadsDirectory: nil, actions: .none)
    #expect(try await library.history(query: "").map(\.url) == ["https://example.com/"])
    #expect(library.archiveInterval() == .day)
    await runtime.close()
  }

  @Test("A second launch reports the import as already done")
  func alreadyImported() async throws {
    let scratch = try Scratch()
    defer { scratch.remove() }
    try scratch.writeLegacy([
      "PRAGMA user_version = 2",
      "CREATE TABLE preferences (key TEXT PRIMARY KEY, value TEXT)",
      "INSERT INTO preferences VALUES ('browsing.searchSuggestions', 'false')",
    ])
    let (runtime, report) = await scratch.openRuntime()
    if case .imported = report.legacy {} else { Issue.record("expected an import, got \(report.legacy)") }
    await runtime.close()
    let (again, second) = await scratch.openRuntime()
    #expect(second.legacy == .alreadyImported)
    #expect(again.omnibox?.remoteSuggestionsEnabled == false)
    await again.close()
  }
}
