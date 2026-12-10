#if canImport(UIKit)
  import Foundation
  import Observation
  import SwiftUI

  @MainActor
  @Observable
  public final class ShareSheetModel {
    public enum Phase: Equatable {
      case loading
      case ready
    }

    public enum Status: Equatable {
      case notPaired
      case macOffline
      case noNetwork
    }

    public enum Row: Hashable {
      case space(String)
      case mac(String)
      case phone
      case open
    }

    public private(set) var phase: Phase = .loading
    public private(set) var item = SharedItem.loading
    public private(set) var snapshot = SystemSnapshot.empty
    public private(set) var recents = ShareRecents()
    public private(set) var macs: [SystemMac] = []
    public private(set) var done: Row?
    public private(set) var completions = 0
    public private(set) var failures = 0
    public private(set) var couldNotSave = false
    public private(set) var isOffline = false
    public private(set) var opensLater = false
    public var macId: String?
    public var query = ""

    @ObservationIgnored private let store: SystemStore?
    @ObservationIgnored private let open: ShareOpenHandoff.Open
    @ObservationIgnored private let finish: () -> Void
    @ObservationIgnored public let cancel: () -> Void
    @ObservationIgnored private let now: () -> Date

    public static let dismissDelay: Duration = .milliseconds(600)

    public init(
      store: SystemStore?,
      open: @escaping ShareOpenHandoff.Open,
      finish: @escaping () -> Void,
      cancel: @escaping () -> Void,
      now: @escaping () -> Date = { .now }
    ) {
      self.store = store
      self.open = open
      self.finish = finish
      self.cancel = cancel
      self.now = now
    }

    public func load(_ request: sending ShareInput.Request) async {
      let store = store
      let loaded = await Self.readStore(store)
      let item = await ShareInput.read(request)
      show(item, snapshot: loaded.0, recents: loaded.1)
    }

    @concurrent
    private static func readStore(_ store: SystemStore?) async -> (SystemSnapshot, ShareRecents) {
      (store?.loadSnapshot() ?? .empty, store?.loadShareRecents() ?? ShareRecents())
    }

    public func show(_ item: SharedItem, snapshot: SystemSnapshot, recents: ShareRecents = ShareRecents()) {
      self.item = item
      self.snapshot = snapshot
      self.recents = recents
      macs = ShareTargets.macs(in: snapshot)
      macId = ShareTargets.preferredMac(in: macs, recents: recents)?.id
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

    public var isSearchable: Bool { spaces.count > ShareTargets.searchThreshold }

    public var phoneSpaces: [SystemSpace] { snapshot.isSyncEnabled ? snapshot.spaces ?? [] : [] }

    public var status: Status? {
      guard item.url != nil else { return nil }
      if macs.isEmpty { return .notPaired }
      if isOffline { return .noNetwork }
      if let mac, ShareTargets.isOffline(mac, now: now()) { return .macOffline }
      return nil
    }

    public var isFinished: Bool { done != nil }

    public func choose(_ url: URL) {
      item = item.choosing(url)
    }

    public func send(to space: SystemSpace?) {
      guard !isFinished, let url = item.url, let mac else { return }
      let spaceId = space?.id ?? spaces.first?.id
      let row: Row = space.map { .space($0.id) } ?? .mac(mac.id)
      let sent = SystemInboxItem(action: .send(to: mac.device), url: url.absoluteString, title: item.title, created: now(), spaceId: spaceId)
      switch store?.enqueueShareSend(sent, now: now) {
      case .queued: OutboxSignal.post()
      case .duplicate: break
      case .failed, nil: return fail()
      }
      complete(row)
    }

    public func addToPhone(_ space: SystemSpace?) {
      guard !isFinished, let url = item.url else { return }
      let added = SystemInboxItem(action: .add, url: url.absoluteString, title: item.title, created: now(), spaceId: space?.id)
      guard store?.enqueue(added) == true else { return fail() }
      complete(.phone)
    }

    public func openInArdia() {
      guard !isFinished else { return }
      if let url = item.url {
        let opened = SystemInboxItem(action: .open, url: url.absoluteString, title: item.title, created: now())
        done = .open
        ShareOpenHandoff.open(opened, store: store, using: open) { [weak self] result in
          guard let self else { return }
          switch result {
          case .opened: finish()
          case .queued:
            opensLater = true
            complete(.open)
          case .failed:
            done = nil
            fail()
          }
        }
      } else if case .search(let query) = item.content {
        done = .open
        open(SystemInputLimits.sharedSearch(query).signedURL) { [weak self] succeeded in
          guard let self else { return }
          if succeeded { finish() }
          else {
            done = nil
            fail()
          }
        }
      }
    }

    private func complete(_ row: Row) {
      couldNotSave = false
      done = row
      completions += 1
      Task { [finish] in
        try? await Task.sleep(for: Self.dismissDelay)
        finish()
      }
    }

    private func fail() {
      couldNotSave = true
      failures += 1
    }
  }
#endif
