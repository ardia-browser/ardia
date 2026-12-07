import Foundation

public struct ShareRecents: Codable, Equatable, Sendable {
  public static let limit = 32
  public static let fileSizeLimit = 16 * 1024
  public static let repeatWindow: TimeInterval = 10

  public struct Use: Codable, Equatable, Sendable {
    public var spaceId: String
    public var macId: String
    public var at: Date
  }

  public struct LastSend: Codable, Equatable, Sendable {
    public var key: String
    public var at: Date
  }

  public var uses: [Use]
  public var lastSend: LastSend?
  public var macId: String?

  public init(uses: [Use] = [], lastSend: LastSend? = nil, macId: String? = nil) {
    self.uses = uses
    self.lastSend = lastSend
    self.macId = macId
  }

  public static func key(url: URL, macId: String, spaceId: String) -> String {
    "\(macId)\n\(spaceId)\n\(url.absoluteString)"
  }

  public func isRepeat(_ key: String, now: Date) -> Bool {
    guard let lastSend, lastSend.key == key else { return false }
    return now.timeIntervalSince(lastSend.at) < Self.repeatWindow
  }

  public func noting(spaceId: String, macId: String, key: String, at: Date) -> ShareRecents {
    var next = self
    next.uses.removeAll { $0.spaceId == spaceId && $0.macId == macId }
    next.uses.insert(Use(spaceId: spaceId, macId: macId, at: at), at: 0)
    next.uses = Array(next.uses.prefix(Self.limit))
    next.lastSend = LastSend(key: key, at: at)
    next.macId = macId
    return next
  }

  public func rank(of spaceId: String, on macId: String) -> Int? {
    uses.filter { $0.macId == macId }.firstIndex { $0.spaceId == spaceId }
  }
}

extension SystemStore {
  var shareRecentsURL: URL { directory.appending(path: "share-recents.json") }

  public func loadShareRecents() -> ShareRecents {
    guard Self.size(of: shareRecentsURL).map({ $0 <= ShareRecents.fileSizeLimit }) == true,
      let data = try? Data(contentsOf: shareRecentsURL),
      let recents = try? JSONDecoder().decode(ShareRecents.self, from: data)
    else { return ShareRecents() }
    return recents
  }

  @discardableResult
  public func save(_ recents: ShareRecents) -> Bool {
    guard let data = try? JSONEncoder().encode(recents), data.count <= ShareRecents.fileSizeLimit else { return false }
    do {
      try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
      try data.write(to: shareRecentsURL, options: [.atomic, Self.fileProtection])
      return true
    } catch {
      return false
    }
  }
}
