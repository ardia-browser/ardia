import Foundation
import Observation

@Observable
public final class ShareSheetModel {
  public enum Phase: Hashable, Sendable {
    case loading
    case ready
  }

  public enum Status: Hashable, Sendable {
    case notPaired
    case macOffline
    case noNetwork
  }

  public enum Row: Hashable, Sendable {
    case space(String)
    case mac(String)
    case phone
    case open
    case pair
  }

  public static let dismissDelay: Duration = .milliseconds(900)

  public private(set) var phase: Phase = .loading
  public private(set) var item = SharedItem.loading
  public private(set) var links: [CheckedLink] = []
  public private(set) var snapshot = SystemSnapshot.empty
  public private(set) var recents = ShareRecents()
  public private(set) var macs: [SystemMac] = []
  public private(set) var pending: Row?
  public private(set) var done: Row?
  public private(set) var completions = 0
  public private(set) var failures = 0
  public private(set) var selections = 0
  public private(set) var saveNote: ShareNote?
  public private(set) var isOffline = false
  public private(set) var opensLater = false
  public private(set) var spaceId: String?
  public var macId: String? {
    didSet {
      guard macId != oldValue else { return }
      query = ""
      spaceId = spaces.first?.id
    }
  }
  public var query = ""

  @ObservationIgnored private let outbox: any OutboxWriter
  @ObservationIgnored private let recentsStore: any ShareRecentsStore
  @ObservationIgnored private let open: (URL) async -> Bool
  @ObservationIgnored private let finish: () -> Void
  @ObservationIgnored public let cancel: () -> Void
  @ObservationIgnored private let signal: () -> Void
  @ObservationIgnored private let nowMs: () -> Int64
  @ObservationIgnored private let dismissDelay: Duration
  @ObservationIgnored private var lastFailure: OutboxFailure?

  public init(
    outbox: any OutboxWriter,
    recentsStore: any ShareRecentsStore = NoShareRecents(),
    open: @escaping (URL) async -> Bool,
    finish: @escaping () -> Void,
    cancel: @escaping () -> Void,
    signal: @escaping () -> Void = OutboxSignal.post,
    nowMs: @escaping () -> Int64 = { Int64(Date().timeIntervalSince1970 * 1000) },
    dismissDelay: Duration = ShareSheetModel.dismissDelay
  ) {
    self.outbox = outbox
    self.recentsStore = recentsStore
    self.open = open
    self.finish = finish
    self.cancel = cancel
    self.signal = signal
    self.nowMs = nowMs
    self.dismissDelay = dismissDelay
  }

  public func show(_ item: SharedItem, snapshot: SystemSnapshot) {
    if case .links(let found) = item.content, let first = found.first {
      links = found
      self.item = SharedItem(content: .page(first))
    } else {
      links = []
      self.item = item
    }
    self.snapshot = snapshot
    recents = recentsStore.load()
    macs = ShareTargets.macs(in: snapshot)
    macId = ShareTargets.preferredMac(in: macs, recents: recents)?.id
    spaceId = spaces.first?.id
    phase = .ready
  }

  public func setOffline(_ offline: Bool) {
    isOffline = offline
  }

  public var mac: SystemMac? { macs.first { $0.id == macId } }

  public var spaces: [SystemSpace] {
    guard let mac else { return [] }
    return ShareTargets.spaces(for: mac, in: snapshot, recents: recents)
  }

  public var visibleSpaces: [SystemSpace] { ShareTargets.filter(spaces, query: query) }

  public var space: SystemSpace? { spaces.first { $0.id == spaceId } }

  public var isSearchable: Bool { spaces.count > ShareTargets.searchThreshold }

  public var phoneSpaces: [SystemSpace] { snapshot.isSyncEnabled ? snapshot.spaces : [] }

  public var hasPage: Bool { item.link != nil }

  public var canSendToMac: Bool { hasPage && mac != nil }

  public var status: Status? {
    guard hasPage else { return nil }
    if macs.isEmpty { return .notPaired }
    if isOffline { return .noNetwork }
    if let mac, ShareTargets.isOffline(mac, nowMs: nowMs()) { return .macOffline }
    return nil
  }

  public var isBusy: Bool { pending != nil || done != nil }

  public var isFinished: Bool { done != nil }

  public var title: ShareTitle {
    guard hasPage else { return .app }
    guard phase == .ready, let mac else { return .anyMac }
    return .mac(ShareTargets.titleName(mac.name))
  }

  public func choose(_ link: CheckedLink) {
    guard !isBusy, links.contains(link), item.link != link else { return }
    item = SharedItem(content: .page(link))
    selections += 1
  }

  public func select(_ space: SystemSpace) {
    guard !isBusy, space.id != spaceId, spaces.contains(where: { $0.id == space.id }) else { return }
    spaceId = space.id
    selections += 1
  }

  public func send() async {
    guard !isBusy, let mac, let request = ShareOutboxPlan.send(item, to: mac, space: space) else { return }
    let target = space
    let row: Row = target.map { .space($0.id) } ?? .mac(mac.id)
    let at = nowMs()
    let key = ShareRecents.key(url: request.url, macId: mac.id, spaceId: target?.id)
    let isRepeat = recents.isRepeat(key, nowMs: at)
    pending = row
    if !isRepeat {
      guard await write(request) else { return fail() }
      signal()
    }
    let lastSend = recents.lastSend
    var next = recents.noting(spaceId: target?.id, macId: mac.id, key: key, atMs: at)
    if isRepeat { next.lastSend = lastSend }
    recentsStore.save(next)
    complete(row)
  }

  public func addToPhone(_ space: SystemSpace?) async {
    guard !isBusy, let request = ShareOutboxPlan.add(item, space: space) else { return }
    pending = .phone
    guard await write(request) else { return fail() }
    signal()
    complete(.phone)
  }

  public func openInArdia() async {
    guard !isBusy, let link = item.link, let request = ShareOutboxPlan.open(item) else { return }
    pending = .open
    if let url = SystemLink.open(url: link.url).url(), await open(url) {
      finish()
      return
    }
    guard await write(request) else { return fail() }
    signal()
    opensLater = true
    complete(.open)
  }

  public func pairMac() async {
    guard !isBusy, let url = SystemLink.macTabs.url() else { return }
    pending = .pair
    if await open(url) {
      finish()
    } else {
      pending = nil
    }
  }

  private func write(_ request: OutboxRequest) async -> Bool {
    lastFailure = await outbox.enqueueInBackground(request)
    return lastFailure == nil
  }

  private func complete(_ row: Row) {
    saveNote = nil
    pending = nil
    done = row
    completions += 1
    let delay = dismissDelay
    Task { [finish] in
      try? await Task.sleep(for: delay)
      finish()
    }
  }

  private func fail() {
    pending = nil
    saveNote = ShareNote(failure: lastFailure)
    failures += 1
  }
}
