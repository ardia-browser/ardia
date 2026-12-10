import Foundation
import Testing
@testable import ArdiaWeb

@Suite struct NavigationPolicyTests {
  nonisolated struct Case: Sendable, CustomTestStringConvertible {
    let url: String
    let mainFrame: Bool
    let download: Bool
    let user: Bool
    let route: LinkRoute

    var testDescription: String { "\(url) main:\(mainFrame) download:\(download) user:\(user)" }
  }

  nonisolated static let cases: [Case] = [
    Case(url: "https://example.com/", mainFrame: true, download: false, user: false, route: .web),
    Case(url: "http://127.0.0.1:8000/", mainFrame: true, download: false, user: false, route: .web),
    Case(url: "https://example.com/file.zip", mainFrame: true, download: true, user: true, route: .download),
    Case(url: "javascript:alert(1)", mainFrame: true, download: false, user: true, route: .blocked),
    Case(url: "javascript:void(0)", mainFrame: false, download: false, user: false, route: .web),
    Case(url: "vbscript:msgbox", mainFrame: true, download: false, user: true, route: .blocked),
    Case(url: "data:text/html,<script>alert(1)</script>", mainFrame: true, download: false, user: true, route: .blocked),
    Case(url: "data:text/plain,hello", mainFrame: true, download: true, user: true, route: .download),
    Case(url: "data:image/png;base64,AAAA", mainFrame: false, download: false, user: false, route: .web),
    Case(url: "blob:https://example.com/1234", mainFrame: true, download: false, user: true, route: .blocked),
    Case(url: "blob:https://example.com/1234", mainFrame: true, download: true, user: true, route: .download),
    Case(url: "file:///etc/passwd", mainFrame: true, download: false, user: true, route: .blocked),
    Case(url: "file:///etc/passwd", mainFrame: true, download: true, user: true, route: .blocked),
    Case(url: "file:///etc/passwd", mainFrame: false, download: false, user: false, route: .blocked),
    Case(url: "about:blank", mainFrame: true, download: false, user: false, route: .web),
    Case(url: "about:config", mainFrame: true, download: false, user: true, route: .blocked),
    Case(url: "tel:+15551234", mainFrame: true, download: false, user: true, route: .external(.phone)),
    Case(url: "mailto:a@b.c", mainFrame: true, download: false, user: false, route: .external(.mail)),
    Case(url: "sms:123", mainFrame: false, download: false, user: false, route: .blocked),
    Case(url: "itms-apps://apps.apple.com/app/id1", mainFrame: true, download: false, user: true, route: .external(.appStore)),
    Case(url: "https://apps.apple.com/app/id1", mainFrame: true, download: false, user: true, route: .external(.appStore)),
    Case(url: "https://apps.apple.com/app/id1", mainFrame: true, download: false, user: false, route: .web),
    Case(url: "zoommtg://join", mainFrame: true, download: false, user: true, route: .external(.other)),
    Case(url: "zoommtg://join", mainFrame: true, download: false, user: false, route: .blocked),
  ]

  @Test(arguments: cases)
  func `routes every scheme the way the decision record says`(_ item: Case) throws {
    let url = try #require(URL(string: item.url))
    let request = NavigationRequest(url: url, isMainFrame: item.mainFrame, shouldDownload: item.download, isUserInitiated: item.user)
    #expect(NavigationPolicy.route(request) == item.route)
  }

  @Test func `a request without a URL or scheme is blocked`() {
    #expect(NavigationPolicy.route(NavigationRequest(url: nil, isMainFrame: true)) == .blocked)
    #expect(NavigationPolicy.route(NavigationRequest(url: URL(string: "example"), isMainFrame: true)) == .blocked)
  }

  @Test func `an oversized URL is blocked before it reaches WebKit`() throws {
    let url = try #require(URL(string: "https://example.com/?q=" + String(repeating: "a", count: NavigationPolicy.longestUrl)))
    #expect(NavigationPolicy.route(NavigationRequest(url: url, isMainFrame: true)) == .blocked)
  }

  @Test func `page links accept only http and https with a host`() {
    #expect(NavigationPolicy.pageLink("https://example.com/a") != nil)
    #expect(NavigationPolicy.pageLink("http://127.0.0.1:8000") != nil)
    #expect(NavigationPolicy.pageLink("https://") == nil)
    #expect(NavigationPolicy.pageLink("file:///tmp/x") == nil)
    #expect(NavigationPolicy.pageLink("data:text/html,hi") == nil)
    #expect(NavigationPolicy.pageLink("") == nil)
  }

  @Test func `an Incognito page can never hand a link to Ardia's own scheme`() throws {
    let link = try #require(URL(string: "ardia://open?url=https%3A%2F%2Ftracker.example%2F%3Fid%3D1"))
    #expect(NavigationPolicy.route(NavigationRequest(url: link, isMainFrame: true, isUserInitiated: true, isPrivate: true)) == .blocked)
    #expect(NavigationPolicy.route(NavigationRequest(url: link, isMainFrame: true, isUserInitiated: true)) == .external(.other))
    let upper = try #require(URL(string: "ARDIA://open?url=https%3A%2F%2Fa.example%2F"))
    #expect(NavigationPolicy.route(NavigationRequest(url: upper, isMainFrame: true, isUserInitiated: true, isPrivate: true)) == .blocked)
  }
}
