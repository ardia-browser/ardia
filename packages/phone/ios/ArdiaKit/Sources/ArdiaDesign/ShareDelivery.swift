import Foundation

public enum ShareSendFailure: String, Codable, Equatable, Sendable {
  case syncOff
  case macGone
  case notSent
  case expired
  case unsupported

  public var detail: String {
    switch self {
    case .syncOff: String(localized: "Turn on Sync to send pages to your Mac.")
    case .macGone: String(localized: "This Mac isn’t syncing with this iPhone.")
    case .notSent: String(localized: "Ardia will keep trying.")
    case .expired: String(localized: "It waited a week and was removed.")
    case .unsupported: String(localized: "Ardia only sends web pages.")
    }
  }

  public var removesItem: Bool {
    self == .expired || self == .unsupported
  }
}

public struct ShareDeliveryFacts: Equatable, Sendable {
  public var syncEnabled: Bool
  public var settled: Bool
  public var spacesByMac: [String: [String]]

  public init(syncEnabled: Bool, settled: Bool, spacesByMac: [String: [String]]) {
    self.syncEnabled = syncEnabled
    self.settled = settled
    self.spacesByMac = spacesByMac
  }
}

public enum ShareDelivery {
  public static let attemptsBeforeSurfacing = 3

  public enum Decision: Equatable, Sendable {
    case send(url: URL, deviceId: String, spaceId: String)
    case wait
    case fail(ShareSendFailure)
  }

  public static func decide(_ item: SystemInboxItem, facts: ShareDeliveryFacts, now: Date) -> Decision {
    guard case .send(let target) = item.action, let url = SharedLink.sendable(item.url) else { return .fail(.unsupported) }
    if SystemStore.isExpired(item, now: now) { return .fail(.expired) }
    guard facts.syncEnabled else { return facts.settled ? .fail(.syncOff) : .wait }
    guard let spaces = facts.spacesByMac[target.id], let first = spaces.first else { return facts.settled ? .fail(.macGone) : .wait }
    let space = item.spaceId.flatMap { spaces.contains($0) ? $0 : nil } ?? first
    return .send(url: url, deviceId: target.id, spaceId: space)
  }

  public static func afterFailedSend(_ item: SystemInboxItem) -> SystemInboxItem {
    var next = item
    next.attempts = (item.attempts ?? 0) + 1
    if next.attempts ?? 0 >= attemptsBeforeSurfacing { next.failure = .notSent }
    return next
  }

  public static func needsSurfacing(_ item: SystemInboxItem) -> Bool {
    item.surfaced != true
  }
}
