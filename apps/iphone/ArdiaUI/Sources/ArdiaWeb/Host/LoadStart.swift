#if canImport(WebKit)
import WebKit

struct LoadStart {
  private enum PageLoad { case none, expected, asked }

  static let progressBeforeStart = 0.1

  private var requested: [WKNavigation] = []
  private var stopped: [WKNavigation] = []
  private var requestedBeforeAsk = 0
  private var pageLoad = PageLoad.none
  private var stopsPageLoad = false
  private var traversalReplacesStopped = false

  var isWaiting: Bool { !requested.isEmpty || pageLoad != .none }
  var holdsStop: Bool { !stopped.isEmpty || stopsPageLoad }

  var stopsNewestLoad: Bool {
    guard let newest = requested.last else { return stopsPageLoad }
    return stopped.contains { $0 === newest }
  }

  static func restoring() -> LoadStart {
    LoadStart(pageLoad: .expected)
  }

  mutating func requested(_ navigation: WKNavigation, keepsStop: Bool) {
    if !keepsStop { dropStop() }
    traversalReplacesStopped = false
    requested.append(navigation)
  }

  mutating func asked(isTraversal: Bool) {
    if isTraversal, let newest = requested.last, !stopped.contains(where: { $0 === newest }) { traversalReplacesStopped = true }
    if pageLoad != .expected {
      stopsPageLoad = false
      requestedBeforeAsk = requested.count
    }
    pageLoad = .asked
  }

  mutating func holdStop(isLoading: Bool, progress: Double) -> Bool {
    guard isWaiting, isLoading, progress <= Self.progressBeforeStart else {
      dropStop()
      return false
    }
    stopped = requested
    stopsPageLoad = pageLoad != .none
    return true
  }

  mutating func startsStopped(_ started: WKNavigation?) -> Bool {
    let own = requested.firstIndex { $0 === started }
    let isStopped = own == nil ? stopsPageLoad : !traversalReplacesStopped && stopped.contains { $0 === started }
    let settled = requested.prefix(own.map { $0 + 1 } ?? requestedBeforeAsk)
    requested.removeFirst(settled.count)
    stopped.removeAll { stop in settled.contains { $0 === stop } }
    requestedBeforeAsk = 0
    pageLoad = .none
    stopsPageLoad = false
    return isStopped
  }

  private mutating func dropStop() {
    stopped = []
    stopsPageLoad = false
  }
}
#endif
