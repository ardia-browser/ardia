import CryptoKit
import Darwin
import Foundation

public struct ShareRecents: Codable, Equatable, Sendable {
  public static let limit = 32
  public static let fileSizeLimit = 16 * 1024
  public static let repeatWindow: TimeInterval = 10

  public struct Use: Codable, Equatable, Sendable {
    public var spaceId: String
    public var macId: String
  }

  enum EnqueueResult {
    case queued
    case pending
    case duplicate
    case failed
  }

  struct Send: Codable, Equatable, Sendable {
    var key: String
    var at: Date
    var id: UUID?
  }

  public private(set) var uses: [Use] = []
  private var sends: [Send] = []
  public private(set) var macId: String?

  public init(macId: String? = nil) {
    self.macId = macId
  }

  static func key(url: URL, macId: String, spaceId: String?) -> String {
    let input = "\(macId)\n\(spaceId ?? "")\n\(url.absoluteString)"
    return Data(SHA256.hash(data: Data(input.utf8))).base64EncodedString()
  }

  private static func isCurrent(_ at: Date, now: Date) -> Bool {
    at <= now && now.timeIntervalSince(at) < repeatWindow
  }

  func isRepeat(_ key: String, now: Date) -> Bool {
    sends.contains { $0.key == key && Self.isCurrent($0.at, now: now) }
  }

  func noting(spaceId: String?, macId: String, key: String, at: Date, id: UUID? = nil) -> ShareRecents {
    var next = self
    if let spaceId {
      next.uses.removeAll { $0.spaceId == spaceId && $0.macId == macId }
      next.uses.insert(Use(spaceId: spaceId, macId: macId), at: 0)
      next.uses = Array(next.uses.prefix(Self.limit))
    }
    next.sends.removeAll { $0.key == key || !Self.isCurrent($0.at, now: at) }
    next.sends.insert(Send(key: key, at: at, id: id), at: 0)
    next.sends = Array(next.sends.prefix(Self.limit))
    next.macId = macId
    return next
  }

  func forgetting(_ key: String, for item: SystemInboxItem) -> ShareRecents {
    var next = self
    next.sends.removeAll { $0.key == key && ($0.id == item.id || ($0.id == nil && $0.at == item.created)) }
    return next
  }

  func encoded() throws -> Data {
    var bounded = self
    let encoder = JSONEncoder()
    var data = try encoder.encode(bounded)
    while data.count > Self.fileSizeLimit && !bounded.uses.isEmpty {
      bounded.uses.removeLast()
      data = try encoder.encode(bounded)
    }
    return data
  }

  public func rank(of spaceId: String, on macId: String) -> Int? {
    uses.filter { $0.macId == macId }.firstIndex { $0.spaceId == spaceId }
  }
}

extension SystemStore {
  private static let shareRecentsWorker = DispatchQueue(label: "com.ardia.share-recents", qos: .utility)

  var shareRecentsURL: URL { directory.appending(path: "share-recents.json") }

  public func loadShareRecents() -> ShareRecents {
    guard Self.size(of: shareRecentsURL).map({ $0 <= ShareRecents.fileSizeLimit }) == true,
      let data = try? Data(contentsOf: shareRecentsURL), data.count <= ShareRecents.fileSizeLimit,
      let recents = try? JSONDecoder().decode(ShareRecents.self, from: data)
    else { return ShareRecents() }
    return recents
  }

  func enqueueShareSend(_ item: SystemInboxItem, now: () -> Date = { .now }) -> ShareRecents.EnqueueResult {
    guard var item = Self.validated(item), let device = item.device, let url = item.url.flatMap(URL.init(string:)) else { return .failed }
    return withShareRecentsLock {
      let recents = loadShareRecents()
      let key = ShareRecents.key(url: url, macId: device.id, spaceId: item.spaceId)
      let at = now()
      if pendingInbox().contains(where: { pending in
        pending.device?.id == device.id && pending.spaceId == item.spaceId
          && SharedLink.sendable(pending.url) == url && pending.failure?.removesItem != true
          && pending.created <= at
      }) { return .pending }
      if recents.isRepeat(key, now: at) { return .duplicate }
      item.created = at
      guard enqueue(item) else { return .failed }
      let next = recents.noting(spaceId: item.spaceId, macId: device.id, key: key, at: at, id: item.id)
      try? saveShareRecents(next)
      return .queued
    } ?? .failed
  }

  public func finishShareSend(_ id: UUID, rejecting failure: ShareSendFailure? = nil, now: @escaping @Sendable () -> Date = { .now }) async -> Bool {
    await withCheckedContinuation { continuation in
      Self.shareRecentsWorker.async {
        func persist() -> SystemInboxItem? {
          guard let item = inboxItem(id), item.device != nil, item.failure?.removesItem != true else { return nil }
          if let failure {
            guard failure.removesItem, update(ShareDelivery.withFailure(failure, on: item)) else { return nil }
          } else {
            guard removeFromInbox(id) else { return nil }
          }
          return item
        }

        let saved = withShareRecentsLock {
          guard let item = persist() else { return false }
          if let device = item.device, let url = SharedLink.sendable(item.url) {
            let recents = loadShareRecents()
            let key = ShareRecents.key(url: url, macId: device.id, spaceId: item.spaceId)
            let next = failure == nil
              ? recents.noting(spaceId: item.spaceId, macId: device.id, key: key, at: now(), id: item.id)
              : recents.forgetting(key, for: item)
            if next != recents { try? saveShareRecents(next) }
          }
          return true
        }
        continuation.resume(returning: saved ?? (persist() != nil))
      }
    }
  }

  private func saveShareRecents(_ recents: ShareRecents) throws {
    try recents.encoded().write(to: shareRecentsURL, options: [.atomic, Self.fileProtection])
  }

  private func withShareRecentsLock<T>(_ work: () -> T) -> T? {
    do {
      try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
      let lock = directory.appending(path: ".share-recents.lock")
      let fd = lock.withUnsafeFileSystemRepresentation { path in
        path.map { Darwin.open($0, O_CREAT | O_RDWR | O_CLOEXEC, 0o600) } ?? -1
      }
      guard fd >= 0 else { return nil }
      defer { Darwin.close(fd) }
      while flock(fd, LOCK_EX) != 0 {
        guard errno == EINTR else { return nil }
      }
      return work()
    } catch {
      return nil
    }
  }
}
