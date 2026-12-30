import Foundation

nonisolated struct HistoryStep: Sendable {
  private var asked: URLRequest?
  private var asksHistory = false
  private var item: URL?
  private var isWaiting = false
  private var isReopening = false
  private var isStopped = false

  var redirect: URLRequest? { isWaiting ? asked : nil }
  var isReopenStopped: Bool { isReopening && isStopped }

  mutating func pageAsked() {
    isWaiting = false
  }

  mutating func allowed(_ request: URLRequest, isHistory: Bool) {
    asked = request
    asksHistory = isHistory
  }

  mutating func started(from page: URL?) {
    ended()
    if asksHistory, let page, Self.site(of: page) == asked?.url.flatMap(Self.site) { item = asked?.url }
    asked = nil
  }

  mutating func failed() {
    item = nil
    isWaiting = false
  }

  mutating func ended() {
    failed()
    isReopening = false
    isStopped = false
  }

  mutating func returned(to url: URL) -> Bool {
    guard url == item, let asked = asked?.url, Self.site(of: asked) != Self.site(of: url) else { return false }
    isWaiting = true
    return true
  }

  mutating func reopened() {
    failed()
    isReopening = true
  }

  mutating func stop() {
    isStopped = item != nil || isReopening
  }

  private static func site(of url: URL) -> String? {
    url.host().map { PageHost.registrable($0.lowercased()) }
  }
}
