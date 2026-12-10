import Darwin
import Foundation

public nonisolated struct LinkKeyStore: Sendable {
  public static let fileName = "link-key"
  static let largestFile = 256

  public let directory: URL

  public init(directory: URL) {
    self.directory = directory
  }

  public static var shared: LinkKeyStore? {
    AppGroup.systemDirectory.map(LinkKeyStore.init(directory:))
  }

  public var file: URL { directory.appending(path: Self.fileName) }

  public func load() -> LinkKey? {
    Self.read(file)
  }

  public func loadOrCreate(generate: () -> LinkKey? = LinkKey.generate) -> LinkKey? {
    if let existing = load() { return existing }
    guard let fresh = generate() else { return nil }
    do {
      try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
      let staged = directory.appending(path: ".\(Self.fileName)-\(UUID().uuidString)")
      try Data(fresh.hex.utf8).write(to: staged, options: [.withoutOverwriting, .completeFileProtectionUntilFirstUserAuthentication])
      defer { try? FileManager.default.removeItem(at: staged) }
      if Self.hardLink(staged, to: file) { return fresh }
      if let winner = load() { return winner }
      _ = try FileManager.default.replaceItemAt(file, withItemAt: staged)
      return load()
    } catch {
      return load()
    }
  }

  static func hardLink(_ source: URL, to target: URL) -> Bool {
    source.withUnsafeFileSystemRepresentation { from in
      target.withUnsafeFileSystemRepresentation { to in
        guard let from, let to else { return false }
        return link(from, to) == 0
      }
    }
  }

  static func read(_ file: URL) -> LinkKey? {
    guard let handle = try? FileHandle(forReadingFrom: file) else { return nil }
    defer { try? handle.close() }
    guard let data = try? handle.read(upToCount: largestFile), data.count == LinkKey.hexLength,
      let text = String(data: data, encoding: .ascii)
    else { return nil }
    return LinkKey(hex: text)
  }
}
