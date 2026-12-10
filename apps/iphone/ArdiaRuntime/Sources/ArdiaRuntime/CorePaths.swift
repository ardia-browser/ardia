import ArdiaSystem
import Foundation

nonisolated public struct CorePaths: Hashable, Sendable {
  public let data: URL
  public let sync: URL
  public let appGroupSystem: URL?
  public let legacyExpoDatabase: URL

  public init(data: URL, sync: URL, appGroupSystem: URL?, legacyExpoDatabase: URL) {
    self.data = data
    self.sync = sync
    self.appGroupSystem = appGroupSystem
    self.legacyExpoDatabase = legacyExpoDatabase
  }

  public static func standard(fileManager: FileManager = .default) throws -> CorePaths {
    let support = try fileManager.url(for: .applicationSupportDirectory, in: .userDomainMask, appropriateFor: nil, create: true)
    return CorePaths(
      data: support.appending(path: "Core", directoryHint: .isDirectory),
      sync: support.appending(path: "Sync", directoryHint: .isDirectory),
      appGroupSystem: AppGroup.systemDirectory,
      legacyExpoDatabase: support.appending(path: "SQLite", directoryHint: .isDirectory).appending(path: "browser.db")
    )
  }

  public static func scratch(in root: URL) -> CorePaths {
    CorePaths(
      data: root.appending(path: "Core", directoryHint: .isDirectory),
      sync: root.appending(path: "Sync", directoryHint: .isDirectory),
      appGroupSystem: root.appending(path: "Group", directoryHint: .isDirectory).appending(path: AppGroup.systemFolder, directoryHint: .isDirectory),
      legacyExpoDatabase: root.appending(path: "SQLite", directoryHint: .isDirectory).appending(path: "browser.db")
    )
  }

  public func prepare(fileManager: FileManager = .default) throws {
    let protection: [FileAttributeKey: Any] = [.protectionKey: FileProtectionType.completeUntilFirstUserAuthentication]
    for directory in [data, sync] + [appGroupSystem].compactMap(\.self) {
      try fileManager.createDirectory(at: directory, withIntermediateDirectories: true, attributes: protection)
      try fileManager.setAttributes(protection, ofItemAtPath: directory.path(percentEncoded: false))
    }
    var excluded = sync
    var values = URLResourceValues()
    values.isExcludedFromBackup = true
    try excluded.setResourceValues(values)
  }
}
