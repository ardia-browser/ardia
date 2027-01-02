import Foundation
import Network
import Synchronization
import Testing
import WebKit
@testable import ArdiaWeb

@Suite("Back or Forward in a restored tab, to a page that now redirects to another site", .serialized, .loadsPages, .timeLimit(.minutes(5)))
struct HistoryRedirectTests {
  enum Step: CaseIterable { case back, forward }

  static func open(_ url: URL, in tab: WebTab) async throws {
    tab.load(url)
    try await waitForPage("\(url) to open") { tab.lastCommittedURL == url && !tab.state.isLoading }
  }

  static func restored(_ site: MovedSite, at middle: URL? = nil, movedTo target: URL, _ steps: (WebTab) async throws -> Void) async throws {
    let scratch = try Scratch()
    defer { scratch.remove() }
    let home = middle ?? site.page("/home")
    let session = ClearOnLeavingTests.session(in: scratch.root)
    let window = try PageWindow()
    defer { window.close() }
    let first = WebTab(id: "moved", isPrivate: false, url: nil, title: "", session: session)
    first.makeLive()
    try window.show(first)
    for page in [site.page("/item"), home, site.page("/item2")] { try await open(page, in: first) }
    first.goBack()
    try await waitForPage("the middle page") { first.lastCommittedURL == home && !first.state.isLoading }
    try #require(first.saveState() != nil)
    first.discard()
    await session.sessions.flushed()

    let tab = WebTab(id: "moved", isPrivate: false, url: home, title: "", session: session)
    tab.makeLive()
    defer { withExtendedLifetime(session) { tab.discard() } }
    try window.show(tab)
    try await waitForPage("the restored page") { tab.lastCommittedURL == home && !tab.state.isLoading }
    try #require(tab.state.canGoBack && tab.state.canGoForward)
    site.move(to: target)
    try await steps(tab)
  }

  @Test("The page it redirects to opens", arguments: Step.allCases)
  func arrives(_ step: Step) async throws {
    let site = try await MovedSite()
    try await Self.restored(site, movedTo: site.other) { tab in
      step == .back ? tab.goBack() : tab.goForward()
      try await waitForPage("the redirect") { tab.state.url == site.other }
      site.release()
      try await waitForPage("the other site") { tab.lastCommittedURL == site.other && tab.state.title == "/other" && !tab.state.isLoading }
      #expect(tab.state.url == site.other)
      #expect(site.asked("/other") == 1)
    }
  }

  @Test("A one-time address that leads back to the page is asked once", arguments: [(true, true), (true, false), (false, false)])
  func returns(fromSite: Bool, withinSite: Bool) async throws {
    let site = try await MovedSite()
    let home = fromSite ? site.page("/home") : site.elsewhere("/home")
    try await Self.restored(site, at: home, movedTo: withinSite ? site.page("/once") : site.elsewhere("/once")) { tab in
      tab.goBack()
      try await waitForPage("the page") { tab.lastCommittedURL == site.page("/item") && tab.state.title == "/item" && !tab.state.isLoading }
      #expect(tab.state.url == site.page("/item"))
      #expect(site.asked("/once") == 1)
      #expect(tab.state.canGoForward == (withinSite || !fromSite))
    }
  }

  @Test("A page of the same site that needs its own process is asked once")
  func opensInOwnProcess() async throws {
    let site = try await MovedSite()
    try await Self.restored(site, movedTo: site.page("/coop")) { tab in
      tab.goBack()
      try await waitForPage("the page") { tab.state.title == "/coop" }
      #expect(site.asked("/coop") == 1)
      #expect(tab.state.canGoForward)
    }
  }

  @Test("Stop ends the load, history stays, and the next one shows as loading and opens", arguments: [0, 20, 100, 400])
  func stops(milliseconds: Int) async throws {
    let site = try await MovedSite()
    try await Self.restored(site, movedTo: site.other) { tab in
      tab.goBack()
      try await waitForPage("the redirect") { tab.state.url == site.other }
      try await Task.sleep(for: .milliseconds(milliseconds))
      tab.stopLoading()
      try await waitForPage("the load to end") { !tab.state.isLoading && tab.state.url == site.page("/home") }
      site.release()
      for _ in 0..<100 {
        try #require(tab.lastCommittedURL == site.page("/home") && tab.state.url == site.page("/home") && !tab.state.isLoading)
        try await Task.sleep(for: .milliseconds(10))
      }
      #expect(site.asked("/other") <= 1)
      let view = try #require(tab.webView)
      #expect(StepWhileWaitingTests.history(view) == [[site.page("/item")], [site.page("/home")], [site.page("/item2")]])

      site.move(to: nil)
      site.hold("/item")
      tab.load(site.page("/item"))
      try await waitForPage("the next load to show") { tab.state.isLoading && tab.state.url == site.page("/item") }
      site.release()
      try await waitForPage("the next page") { tab.lastCommittedURL == site.page("/item") && !tab.state.isLoading }
      #expect(tab.state.url == site.page("/item"))
    }
  }

  enum StopPoint: CaseIterable {
    case redirect, turnAfterRedirect, dropped, reopened

    var tries: Int { self == .redirect || self == .turnAfterRedirect ? 4 : 1 }
  }

  private final class StopAt {
    private(set) var hasStopped = false
    private(set) var wasStillLoading = false
    private let point: StopPoint
    private let other: URL
    private let tab: WebTab
    private let next: () -> Void
    private var addresses: [URL] = []
    private var watch: NSKeyValueObservation?

    init(_ point: StopPoint, of other: URL, in tab: WebTab, _ view: WKWebView, then next: @escaping () -> Void = {}) {
      self.point = point
      self.other = other
      self.tab = tab
      self.next = next
      watch = view.observe(\.url) { [weak self] view, _ in
        MainActor.assumeIsolated { self?.moved(to: view.url) }
      }
    }

    private var isThere: Bool {
      let redirects = addresses.count { $0 == other }
      return switch point {
      case .redirect, .turnAfterRedirect: redirects == 1
      case .dropped: redirects == 1 && addresses.last != other
      case .reopened: redirects == 2
      }
    }

    private func moved(to url: URL?) {
      guard let url, url != addresses.last else { return }
      addresses.append(url)
      guard watch != nil, isThere else { return }
      watch = nil
      if point == .turnAfterRedirect || point == .reopened { Task { stop() } } else { stop() }
    }

    private func stop() {
      tab.stopLoading()
      wasStillLoading = tab.webView?.isLoading == true
      hasStopped = true
      next()
    }
  }

  @Test("Stop at each moment of the redirect puts history back, and the stopped address never returns", arguments: StopPoint.allCases, Step.allCases)
  func stopsAt(_ point: StopPoint, step: Step) async throws {
    for _ in 1...point.tries { try await stopsOnce(at: point, step: step) }
  }

  private func stopsOnce(at point: StopPoint, step: Step) async throws {
    let site = try await MovedSite()
    try await Self.restored(site, movedTo: site.other) { tab in
      let view = try #require(tab.webView)
      let home = site.page("/home")
      let stop = StopAt(point, of: site.other, in: tab, view)
      step == .back ? tab.goBack() : tab.goForward()
      try await waitForPage("the Stop") { stop.hasStopped }
      try await waitForPage("the load to end") { !tab.state.isLoading && tab.state.url == home }
      site.release()
      let places = [[site.page("/item")], [home], [site.page("/item2")]]
      try await waitForPage("history to come back", seen: { ", it is \(StepWhileWaitingTests.history(view)), loading \(view.isLoading)" }) {
        #expect(tab.state.url == home && !tab.state.isLoading)
        return !view.isLoading && StepWhileWaitingTests.history(view) == places
      }
      for _ in 0..<60 {
        try #require(tab.lastCommittedURL == home && tab.state.url == home && !tab.state.isLoading)
        try await Task.sleep(for: .milliseconds(5))
      }
      #expect(StepWhileWaitingTests.history(view) == places)
      #expect(site.asked("/other") <= 1)

      site.move(to: nil)
      tab.goForward()
      try await waitForPage("Forward from the page on screen") { tab.lastCommittedURL == site.page("/item2") && !tab.state.isLoading }
    }
  }

  enum Newer: CaseIterable { case address, script }

  @Test("A page asked for while WebKit still cancels the stopped load opens", arguments: StopPoint.allCases, Newer.allCases)
  func newerLoadOpens(_ point: StopPoint, _ newer: Newer) async throws {
    let site = try await MovedSite()
    try await Self.restored(site, movedTo: site.other) { tab in
      let view = try #require(tab.webView)
      let next = site.page("/next")
      let stop = StopAt(point, of: site.other, in: tab, view) {
        switch newer {
        case .address: tab.load(next)
        case .script: view.evaluateJavaScript("location.href = '/next'; 1") { _, _ in }
        }
      }
      tab.goBack()
      try await waitForPage("the Stop") { stop.hasStopped }
      try await waitForPage("the newer page", seen: { ", the tab is at \(String(describing: tab.state.url)), WebKit was loading \(stop.wasStillLoading)" }) {
        tab.lastCommittedURL == next && tab.state.title == "/next" && !tab.state.isLoading
      }
      #expect(tab.state.url == next && view.backForwardList.currentItem?.url == next)
      #expect(site.asked("/next") == 1)
    }
  }

  @Test("Stop right after the redirect is reopened keeps it from opening, and the next tapped link opens")
  func stopsReopened() async throws {
    let site = try await MovedSite()
    try await Self.restored(site, movedTo: site.other) { tab in
      let view = try #require(tab.webView)
      var redirects = 0
      let watch = view.observe(\.url) { view, _ in
        MainActor.assumeIsolated {
          guard view.url == site.other else { return }
          redirects += 1
          guard redirects == 2 else { return }
          Task { tab.stopLoading() }
        }
      }
      defer { watch.invalidate() }
      tab.goBack()
      try await waitForPage("the reopened redirect") { redirects == 2 }
      try await waitForPage("the load to end") {
        !tab.state.isLoading && !view.isLoading && tab.state.url == site.page("/home")
          && StepWhileWaitingTests.history(view) == [[site.page("/item")], [site.page("/home")], [site.page("/item2")]]
      }
      _ = try await view.evaluateJavaScript("const link = document.createElement('a'); link.href = '/next'; document.body.append(link); link.click(); 1")
      try await waitForPage("the tapped link") { tab.lastCommittedURL == site.page("/next") && tab.state.title == "/next" && !tab.state.isLoading }
      #expect(redirects == 2)
      #expect(site.asked("/other") <= 1)
    }
  }
}

nonisolated final class MovedSite: Sendable {
  private struct Traffic {
    var target: URL?
    var holds: Set<String> = ["/other"]
    var asked: [String] = []
    var held: [(NWConnection, String)] = []
  }

  private let queue = DispatchQueue(label: "moved-site")
  private let listener: NWListener
  private let traffic = Mutex(Traffic())
  private let port: UInt16

  init() async throws {
    let parameters = NWParameters.tcp
    parameters.requiredLocalEndpoint = .hostPort(host: .ipv4(.loopback), port: .any)
    let listener = try NWListener(using: parameters)
    self.listener = listener
    let (states, reports) = AsyncStream.makeStream(of: NWListener.State.self)
    listener.stateUpdateHandler = { reports.yield($0) }
    let (connections, arrivals) = AsyncStream.makeStream(of: NWConnection.self)
    listener.newConnectionHandler = { arrivals.yield($0) }
    listener.start(queue: queue)
    for await state in states {
      if case .failed(let error) = state { throw error }
      if case .ready = state { break }
    }
    port = try #require(listener.port).rawValue
    Task { [weak self] in
      for await connection in connections { self?.accept(connection) }
    }
  }

  deinit { listener.cancel() }

  var other: URL { elsewhere("/other") }

  func elsewhere(_ path: String) -> URL { URL(string: "http://localhost:\(port)\(path)")! }

  func page(_ path: String) -> URL { URL(string: "http://127.0.0.1:\(port)\(path)")! }

  func move(to target: URL?) { traffic.withLock { $0.target = target } }

  func hold(_ path: String) { traffic.withLock { $0.holds = [path] } }

  func asked(_ path: String) -> Int { traffic.withLock { $0.asked.count { $0 == path } } }

  func release() {
    let held = traffic.withLock { traffic in
      traffic.holds = []
      defer { traffic.held = [] }
      return traffic.held
    }
    for (connection, path) in held { show(path, on: connection) }
  }

  private func accept(_ connection: NWConnection) {
    connection.start(queue: queue)
    read(connection, Data())
  }

  private func read(_ connection: NWConnection, _ earlier: Data) {
    connection.receive(minimumIncompleteLength: 1, maximumLength: 8192) { [weak self] data, _, isComplete, error in
      let head = earlier + (data ?? Data())
      if let self, let end = head.range(of: Data("\r\n".utf8)) {
        let words = String(decoding: head[..<end.lowerBound], as: UTF8.self).split(separator: " ")
        words.count > 1 ? self.answer(String(words[1]), on: connection) : connection.cancel()
      } else if let self, !isComplete, error == nil, head.count < 65536 {
        self.read(connection, head)
      } else {
        connection.cancel()
      }
    }
  }

  private func answer(_ path: String, on connection: NWConnection) {
    let (target, waits) = traffic.withLock { traffic -> (URL?, Bool) in
      traffic.asked.append(path)
      let waits = traffic.holds.contains(path)
      if waits { traffic.held.append((connection, path)) }
      if path == "/once" { traffic.target = nil }
      return (path == "/once" ? page("/item") : path.hasPrefix("/item") ? traffic.target : nil, waits)
    }
    if let target {
      send("302 Found", "Location: \(target)", "", on: connection)
    } else if !waits {
      show(path, on: connection)
    }
  }

  private func show(_ path: String, on connection: NWConnection) {
    let policy = path == "/coop" ? "\r\nCross-Origin-Opener-Policy: same-origin" : ""
    send("200 OK", "Content-Type: text/html\(policy)", "<title>\(path)</title>\(path)", on: connection)
  }

  private func send(_ status: String, _ header: String, _ body: String, on connection: NWConnection) {
    let head = "HTTP/1.1 \(status)\r\n\(header)\r\nCache-Control: no-store\r\nContent-Length: \(body.utf8.count)\r\nConnection: close\r\n\r\n"
    connection.send(content: Data((head + body).utf8), completion: .contentProcessed { _ in connection.cancel() })
  }
}
