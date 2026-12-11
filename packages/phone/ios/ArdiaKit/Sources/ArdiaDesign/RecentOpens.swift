import Foundation

public struct RecentOpens: Equatable, Sendable {
  public static let window: TimeInterval = 10
  public static let limit = 128

  private var inFlight: Set<UUID> = []
  private var opened: [(id: UUID, at: Date)] = []

  public init() {}

  public mutating func begin(_ id: UUID, now: Date, store: SystemStore? = nil) -> Bool {
    opened.removeAll { now.timeIntervalSince($0.at) >= Self.window || $0.at > now }
    guard store?.hasConsumedShareOpen(id) != true, !opened.contains(where: { $0.id == id }) else { return false }
    return inFlight.insert(id).inserted
  }

  public mutating func accept(_ id: UUID, now: Date, store: SystemStore? = nil) {
    guard inFlight.remove(id) != nil else { return }
    opened.append((id, now))
    if opened.count > Self.limit { opened.removeFirst(opened.count - Self.limit) }
    if let store, store.recordShareOpen(id) {
      store.removeOpenFromInbox(id)
    }
  }

  public static func == (left: RecentOpens, right: RecentOpens) -> Bool {
    left.inFlight == right.inFlight && left.opened.elementsEqual(right.opened) { $0.id == $1.id && $0.at == $1.at }
  }
}

extension SystemStore {
  private var consumedOpensDirectory: URL { directory.appending(path: "ConsumedOpens", directoryHint: .isDirectory) }

  private func consumedOpenFile(_ id: UUID) -> URL {
    consumedOpensDirectory.appending(path: id.uuidString)
  }

  func hasConsumedShareOpen(_ id: UUID) -> Bool {
    FileManager.default.fileExists(atPath: consumedOpenFile(id).path(percentEncoded: false))
  }

  func recordShareOpen(_ id: UUID) -> Bool {
    let marker = consumedOpenFile(id)
    let files = FileManager.default
    guard !hasConsumedShareOpen(id) else { return true }
    guard contains(id) else { return true }
    do {
      try files.createDirectory(at: consumedOpensDirectory, withIntermediateDirectories: true)
      try Data().write(to: marker, options: [.withoutOverwriting, Self.fileProtection])
      return true
    } catch {
      return hasConsumedShareOpen(id) || removeFromInbox(id)
    }
  }

  public func removeOpenFromInbox(_ id: UUID) {
    if removeFromInbox(id) {
      try? FileManager.default.removeItem(at: consumedOpenFile(id))
    }
  }
}
