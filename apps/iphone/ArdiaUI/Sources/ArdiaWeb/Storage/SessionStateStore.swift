import Foundation

nonisolated public final class SessionStateStore: Sendable {
  public static let longest = 4 * 1024 * 1024
  public let directory: URL?

  public init(directory: URL?) {
    self.directory = directory
  }

  public static func standard() -> SessionStateStore {
    let base = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask).first
    return SessionStateStore(directory: base?.appending(path: "ArdiaWeb/Sessions", directoryHint: .isDirectory))
  }

  public func save(_ data: Data, for tabID: String) {
    guard data.count <= Self.longest, let file = file(for: tabID), let directory else { return }
    do {
      try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
      #if os(iOS)
      try data.write(to: file, options: [.atomic, .completeFileProtectionUntilFirstUserAuthentication])
      #else
      try data.write(to: file, options: .atomic)
      #endif
    } catch {
      remove(tabID)
    }
  }

  public func load(_ tabID: String) -> Data? {
    guard let file = file(for: tabID) else { return nil }
    guard let size = try? file.resourceValues(forKeys: [.fileSizeKey]).fileSize, size > 0, size <= Self.longest else { return nil }
    return try? Data(contentsOf: file, options: .mappedIfSafe)
  }

  public func remove(_ tabID: String) {
    guard let file = file(for: tabID) else { return }
    try? FileManager.default.removeItem(at: file)
  }

  public func prune(keeping tabIDs: Set<String>) {
    guard let directory, let names = try? FileManager.default.contentsOfDirectory(atPath: directory.path(percentEncoded: false)) else { return }
    let kept = Set(tabIDs.compactMap { TabFileName.make($0, extension: "session") })
    for name in names where name.hasSuffix(".session") && !kept.contains(name) {
      try? FileManager.default.removeItem(at: directory.appending(path: name))
    }
  }

  func file(for tabID: String) -> URL? {
    guard let directory, let name = TabFileName.make(tabID, extension: "session") else { return nil }
    return directory.appending(path: name)
  }
}
