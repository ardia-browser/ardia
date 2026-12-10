import ArdiaCoreKit
import ArdiaWeb
import Foundation

public final class DownloadRecorder: DownloadObserving {
  public static let progressInterval: TimeInterval = 2

  private let runtime: CoreRuntime
  private let forward: (any DownloadObserving)?
  private let uptime: () -> TimeInterval
  private let wallClock: () -> Date
  private var lastWrite: [UUID: (at: TimeInterval, running: Bool)] = [:]

  public init(
    runtime: CoreRuntime, forwardingTo forward: (any DownloadObserving)?, uptime: @escaping () -> TimeInterval = { ProcessInfo.processInfo.systemUptime },
    wallClock: @escaping () -> Date = { .now }
  ) {
    self.runtime = runtime
    self.forward = forward
    self.uptime = uptime
    self.wallClock = wallClock
  }

  public func downloadChanged(_ item: DownloadCenter.Item) {
    forward?.downloadChanged(item)
    guard let record = record(for: item) else { return }
    let runtime = runtime
    Task { _ = try? await runtime.openedClient()?.downloads.put(record: record) }
  }

  func record(for item: DownloadCenter.Item) -> DownloadRecord? {
    record(
      id: item.id, name: item.name, isPrivate: item.isPrivate, startedAt: item.startedAt, received: item.received, expected: item.expected,
      phase: item.phase, site: item.site)
  }

  func record(
    id: UUID, name: String, isPrivate: Bool, startedAt: TimeInterval, received: Int64, expected: Int64?, phase: DownloadCenter.Item.Phase,
    site: String?
  ) -> DownloadRecord? {
    guard !isPrivate else { return nil }
    let now = uptime()
    let running = phase == .running
    if running, let last = lastWrite[id], last.running, now - last.at < Self.progressInterval { return nil }
    if running { lastWrite[id] = (now, true) } else { lastWrite[id] = nil }
    let started = wallClock().addingTimeInterval(startedAt - now)
    let state: DownloadState
    var failure: String?
    var finished: Int64?
    switch phase {
    case .running:
      state = .running
    case .finished:
      state = .finished
      finished = wallClock().unixMilliseconds
    case .failed(let reason):
      state = reason == .cancelled ? .cancelled : .failed
      failure = reason == .cancelled ? nil : reason.detail
      finished = wallClock().unixMilliseconds
    }
    let source = site.flatMap { site -> String? in
      let lower = site.lowercased()
      return (lower.hasPrefix("https://") || lower.hasPrefix("http://")) && site.utf8.count <= 8192 ? site : nil
    }
    return DownloadRecord(
      id: id.uuidString.lowercased(),
      sourceUrl: source ?? "",
      fileName: cleanFileName(name: name),
      mimeType: nil,
      expectedBytes: expected,
      receivedBytes: received,
      state: state,
      failure: failure,
      startedMs: started.unixMilliseconds,
      finishedMs: finished
    )
  }
}
