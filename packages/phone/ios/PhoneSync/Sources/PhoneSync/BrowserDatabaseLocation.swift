import Darwin
import Foundation
import os

public struct BrowserDatabaseLocation: Sendable {
  public static let fileName = "browser.db"
  public static let sidecarSuffixes = ["-journal", "-wal", "-shm"]
  public static let familyNames = sidecarSuffixes.map { fileName + $0 } + [fileName]

  public enum Failure: Error, Equatable {
    case moveFailed(Int32)
  }

  public typealias Move = @Sendable (URL, URL) throws -> Void

  public let filesVisibleFolder: URL
  public let privateFolder: URL

  public init(filesVisibleFolder: URL, privateFolder: URL) {
    self.filesVisibleFolder = filesVisibleFolder
    self.privateFolder = privateFolder
  }

  public static let app = BrowserDatabaseLocation(
    filesVisibleFolder: URL.documentsDirectory.appending(path: "SQLite", directoryHint: .isDirectory),
    privateFolder: URL.applicationSupportDirectory.appending(path: "SQLite", directoryHint: .isDirectory)
  )

  public static let settledFolder: URL? = {
    do {
      return try app.settle()
    } catch {
      Logger(subsystem: "com.ardia.browser.ios", category: "database").error("browser database move did not finish: \(String(describing: error), privacy: .public)")
      return nil
    }
  }()

  public static var settledFile: URL? { settledFolder?.appending(path: fileName) }

  var movingFolder: URL { privateFolder.deletingLastPathComponent().appending(path: "SQLite-moving", directoryHint: .isDirectory) }

  public static let rename: Move = { from, to in
    let failure: Int32 = from.withUnsafeFileSystemRepresentation { source in
      to.withUnsafeFileSystemRepresentation { target in
        guard let source, let target else { return EINVAL }
        return Darwin.rename(source, target) == 0 ? 0 : errno
      }
    }
    guard failure == 0 else { throw Failure.moveFailed(failure) }
  }

  @discardableResult
  public func settle(now: Date = .now, move: Move = BrowserDatabaseLocation.rename) throws -> URL {
    let manager = FileManager.default
    if exists(privateFolder.appending(path: Self.fileName)) {
      try keepStrayCopies(now: now, move: move)
      removeIfEmpty(filesVisibleFolder)
      return privateFolder
    }
    let leftBehind = family(in: filesVisibleFolder)
    guard !leftBehind.isEmpty || exists(movingFolder) else {
      removeIfEmpty(filesVisibleFolder)
      return privateFolder
    }
    try manager.createDirectory(at: movingFolder, withIntermediateDirectories: true)
    for name in leftBehind where !exists(movingFolder.appending(path: name)) {
      try move(filesVisibleFolder.appending(path: name), movingFolder.appending(path: name))
    }
    if exists(privateFolder) {
      try move(privateFolder, aside(privateFolder, label: "stale", now: now))
    }
    try move(movingFolder, privateFolder)
    try keepStrayCopies(now: now, move: move)
    removeIfEmpty(filesVisibleFolder)
    return privateFolder
  }

  private func keepStrayCopies(now: Date, move: Move) throws {
    let strays = family(in: filesVisibleFolder)
    guard !strays.isEmpty else { return }
    let kept = aside(privateFolder, label: "left-in-documents", now: now)
    try FileManager.default.createDirectory(at: kept, withIntermediateDirectories: true)
    for name in strays {
      try move(filesVisibleFolder.appending(path: name), kept.appending(path: name))
    }
  }

  public static func setAside(_ name: String, in folder: URL, stamp: String, move: Move = BrowserDatabaseLocation.rename) throws -> Bool {
    guard isPlainName(name), isPlainName(stamp) else { return false }
    let manager = FileManager.default
    let database = folder.appending(path: name)
    guard manager.fileExists(atPath: database.path(percentEncoded: false)) else { return false }
    for suffix in sidecarSuffixes {
      let sidecar = folder.appending(path: name + suffix)
      if manager.fileExists(atPath: sidecar.path(percentEncoded: false)) {
        try move(sidecar, folder.appending(path: "\(name).corrupt-\(stamp)\(suffix)"))
      }
    }
    try move(database, folder.appending(path: "\(name).corrupt-\(stamp)"))
    return true
  }

  static func isPlainName(_ name: String) -> Bool {
    !name.isEmpty && name.count <= 128 && !name.hasPrefix(".") && name.allSatisfy { $0.isASCII && ($0.isLetter || $0.isNumber || $0 == "." || $0 == "-" || $0 == "_") }
  }

  private func family(in folder: URL) -> [String] {
    Self.familyNames.filter { exists(folder.appending(path: $0)) }
  }

  private func exists(_ url: URL) -> Bool {
    FileManager.default.fileExists(atPath: url.path(percentEncoded: false))
  }

  private func removeIfEmpty(_ folder: URL) {
    _ = folder.withUnsafeFileSystemRepresentation { path in path.map { rmdir($0) } }
  }

  private func aside(_ folder: URL, label: String, now: Date) -> URL {
    let stamp = Int(now.timeIntervalSince1970 * 1000)
    var candidate = folder.deletingLastPathComponent().appending(path: "SQLite-\(label)-\(stamp)", directoryHint: .isDirectory)
    var attempt = 1
    while exists(candidate) {
      attempt += 1
      candidate = folder.deletingLastPathComponent().appending(path: "SQLite-\(label)-\(stamp)-\(attempt)", directoryHint: .isDirectory)
    }
    return candidate
  }
}
