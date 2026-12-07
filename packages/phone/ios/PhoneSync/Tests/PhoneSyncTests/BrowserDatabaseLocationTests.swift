import Foundation
import SQLite3
import Synchronization
import Testing
@testable import PhoneSync

struct BrowserDatabaseLocationTests {
  final class Container {
    let root = FileManager.default.temporaryDirectory.appending(path: "db-location-\(UUID().uuidString)", directoryHint: .isDirectory)
    var documents: URL { root.appending(path: "Documents/SQLite", directoryHint: .isDirectory) }
    var support: URL { root.appending(path: "Library/Application Support/SQLite", directoryHint: .isDirectory) }
    var location: BrowserDatabaseLocation { BrowserDatabaseLocation(filesVisibleFolder: documents, privateFolder: support) }

    init() throws {
      try FileManager.default.createDirectory(at: documents, withIntermediateDirectories: true)
      try FileManager.default.createDirectory(at: support.deletingLastPathComponent(), withIntermediateDirectories: true)
    }

    deinit { try? FileManager.default.removeItem(at: root) }

    func names(_ folder: URL) -> [String] {
      ((try? FileManager.default.contentsOfDirectory(atPath: folder.path(percentEncoded: false))) ?? []).sorted()
    }

    func exists(_ folder: URL) -> Bool {
      FileManager.default.fileExists(atPath: folder.path(percentEncoded: false))
    }

    func writeCrashedDatabase(titles: [String]) throws {
      let live = root.appending(path: "live-\(UUID().uuidString)", directoryHint: .isDirectory)
      try FileManager.default.createDirectory(at: live, withIntermediateDirectories: true)
      try FileManager.default.createDirectory(at: documents, withIntermediateDirectories: true)
      var handle: OpaquePointer?
      #expect(sqlite3_open(live.appending(path: "browser.db").path(percentEncoded: false), &handle) == SQLITE_OK)
      defer { sqlite3_close(handle) }
      #expect(sqlite3_exec(handle, "PRAGMA journal_mode = WAL; PRAGMA wal_autocheckpoint = 0; CREATE TABLE tabs (title TEXT NOT NULL)", nil, nil, nil) == SQLITE_OK)
      for title in titles {
        #expect(sqlite3_exec(handle, "INSERT INTO tabs VALUES ('\(title)')", nil, nil, nil) == SQLITE_OK)
      }
      for name in ["browser.db", "browser.db-wal", "browser.db-shm"] {
        try FileManager.default.copyItem(at: live.appending(path: name), to: documents.appending(path: name))
      }
    }

    func titles(in folder: URL) -> [String] {
      var handle: OpaquePointer?
      guard sqlite3_open(folder.appending(path: "browser.db").path(percentEncoded: false), &handle) == SQLITE_OK else { return [] }
      defer { sqlite3_close(handle) }
      var statement: OpaquePointer?
      guard sqlite3_prepare_v2(handle, "SELECT title FROM tabs ORDER BY rowid", -1, &statement, nil) == SQLITE_OK else { return [] }
      defer { sqlite3_finalize(statement) }
      var titles: [String] = []
      while sqlite3_step(statement) == SQLITE_ROW { titles.append(String(cString: sqlite3_column_text(statement, 0))) }
      return titles
    }
  }

  struct Crash: Error {}

  static func crashing(after allowed: Int) -> BrowserDatabaseLocation.Move {
    let count = Mutex(0)
    return { from, to in
      let attempt = count.withLock { value in
        value += 1
        return value
      }
      guard attempt <= allowed else { throw Crash() }
      try BrowserDatabaseLocation.rename(from, to)
    }
  }

  @Test func `an upgrade moves the database with the writes still in its log out of Documents`() throws {
    let container = try Container()
    try container.writeCrashedDatabase(titles: ["Red Pandas", "Otters"])
    #expect(container.names(container.documents).contains("browser.db-wal"))

    #expect(try container.location.settle() == container.support)

    #expect(!container.exists(container.documents))
    #expect(container.names(container.support) == ["browser.db", "browser.db-shm", "browser.db-wal"])
    #expect(container.titles(in: container.support) == ["Red Pandas", "Otters"])
  }

  @Test(arguments: 0...6)
  func `a move stopped after any step finishes on the next launch without losing a write`(stepsBeforeCrash: Int) throws {
    let container = try Container()
    try container.writeCrashedDatabase(titles: ["Red Pandas", "Otters"])

    do {
      try container.location.settle(move: Self.crashing(after: stepsBeforeCrash))
    } catch is Crash {}
    let orphanLogs = container.names(container.support).filter { $0.hasPrefix("browser.db-") }
    #expect(orphanLogs.isEmpty || container.exists(container.support.appending(path: "browser.db")))

    try container.location.settle()
    try container.location.settle()

    #expect(container.names(container.support) == ["browser.db", "browser.db-shm", "browser.db-wal"])
    #expect(container.titles(in: container.support) == ["Red Pandas", "Otters"])
    #expect(!container.exists(container.documents))
    #expect(!container.exists(container.root.appending(path: "Library/Application Support/SQLite-moving")))
  }

  @Test func `a first launch has nothing to move and opens in Application Support`() throws {
    let container = try Container()
    try FileManager.default.removeItem(at: container.documents)

    #expect(try container.location.settle() == container.support)
    #expect(container.names(container.root.appending(path: "Library/Application Support")).isEmpty)
    #expect(!container.exists(container.documents))
  }

  @Test func `a database an older build left in Documents after the move is kept aside, out of Files, and the moved one wins`() throws {
    let container = try Container()
    try container.writeCrashedDatabase(titles: ["Moved"])
    try container.location.settle()
    try container.writeCrashedDatabase(titles: ["Older Build"])

    try container.location.settle()

    #expect(!container.exists(container.documents))
    #expect(container.titles(in: container.support) == ["Moved"])
    let kept = try #require(container.names(container.root.appending(path: "Library/Application Support")).first { $0.hasPrefix("SQLite-left-in-documents-") })
    #expect(container.titles(in: container.root.appending(path: "Library/Application Support/\(kept)")) == ["Older Build"])
  }

  @Test func `other files in the Documents folder stay where they are`() throws {
    let container = try Container()
    try container.writeCrashedDatabase(titles: ["Red Pandas"])
    try Data("lab".utf8).write(to: container.documents.appending(path: "page-lab.db"))

    try container.location.settle()

    #expect(container.names(container.documents) == ["page-lab.db"])
    #expect(container.titles(in: container.support) == ["Red Pandas"])
  }

  @Test func `a corrupt database is set aside with its log, log first, and nothing named outside the folder is touched`() throws {
    let container = try Container()
    try container.writeCrashedDatabase(titles: ["Red Pandas"])
    try container.location.settle()

    #expect(try BrowserDatabaseLocation.setAside("browser.db", in: container.support, stamp: "42"))
    #expect(container.names(container.support) == ["browser.db.corrupt-42", "browser.db.corrupt-42-shm", "browser.db.corrupt-42-wal"])

    #expect(try !BrowserDatabaseLocation.setAside("../Documents/browser.db", in: container.support, stamp: "43"))
    #expect(try !BrowserDatabaseLocation.setAside("browser.db", in: container.support, stamp: "../43"))
    #expect(try !BrowserDatabaseLocation.setAside("browser.db", in: container.support, stamp: "44"))
  }

  @Test(arguments: 0...2)
  func `setting aside stopped midway never leaves a fresh database beside the old log`(stepsBeforeCrash: Int) throws {
    let container = try Container()
    try container.writeCrashedDatabase(titles: ["Red Pandas"])
    try container.location.settle()

    do {
      _ = try BrowserDatabaseLocation.setAside("browser.db", in: container.support, stamp: "7", move: Self.crashing(after: stepsBeforeCrash))
    } catch is Crash {}
    let left = container.names(container.support).filter { $0.hasPrefix("browser.db-") }
    #expect(left.isEmpty || container.exists(container.support.appending(path: "browser.db")))
  }
}
