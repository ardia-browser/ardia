import Foundation
import Testing
@testable import ArdiaWeb

@Suite struct PopupGateTests {
  @Test func `pages open at most three windows in ten seconds across the session`() {
    var gate = PopupGate()
    let admitted = [100, 100.1, 100.2, 100.3, 109.9, 110.0].map { now in
      let hasRoom = gate.hasRoom(at: now)
      if hasRoom { gate.record(at: now) }
      return hasRoom
    }
    #expect(admitted == [true, true, true, false, false, true])
  }

  @Test func `a clock that runs backwards does not keep a page blocked`() {
    var gate = PopupGate()
    for _ in 0..<PopupGate.limit { gate.record(at: 500) }
    #expect(gate.hasRoom(at: 10))
  }
}

@Suite struct BlockedPopupPolicyTests {
  let page = URL(string: "https://news.example/article")

  @Test(arguments: [
    ("https://ads.example/x", "https://ads.example/x"),
    ("/login?next=1", "https://news.example/login?next=1"),
    ("child.html", "https://news.example/child.html"),
    ("http://plain.example/", "http://plain.example/"),
  ])
  func `reported targets resolve against the page`(_ reported: String, _ expected: String) {
    #expect(BlockedPopupPolicy.target(reported, page: page)?.absoluteString == expected)
  }

  @Test(arguments: [
    "", "javascript:alert(1)", "data:text/html,<b>x</b>", "file:///etc/hosts", "blob:https://news.example/1", "tel:5551234", "about:blank",
  ])
  func `targets that are not web pages are never offered`(_ reported: String) {
    #expect(BlockedPopupPolicy.target(reported, page: page) == nil)
  }

  @Test func `non-string and oversized reports are refused`() {
    #expect(BlockedPopupPolicy.target(42, page: page) == nil)
    #expect(BlockedPopupPolicy.target(["url": "https://a.example"], page: page) == nil)
    let huge = "https://a.example/" + String(repeating: "a", count: BlockedPopupPolicy.longestReport)
    #expect(BlockedPopupPolicy.target(huge, page: page) == nil)
    #expect(BlockedPopupPolicy.target("https://a.example", page: nil) == nil)
  }

  @Test func `one question per page, and Block silences the rest of that page`() throws {
    let url = try #require(URL(string: "https://ads.example/"))
    var policy = BlockedPopupPolicy()
    var outcomes = [policy.blocked(url, isAllowed: false, at: 100), policy.blocked(url, isAllowed: false, at: 100)]
    policy.answered(allowed: false)
    outcomes.append(policy.blocked(url, isAllowed: false, at: 100))
    policy.documentChanged()
    outcomes.append(policy.blocked(url, isAllowed: false, at: 100))
    policy.answered(allowed: true)
    outcomes.append(policy.blocked(url, isAllowed: false, at: 100))
    #expect(outcomes == [.ask(url), .ignore, .ignore, .ask(url), .ask(url)])
  }

  @Test func `a pop-up Ardia refused is not reported as blocked, but the next blocked one is`() throws {
    let url = try #require(URL(string: "https://ads.example/"))
    var policy = BlockedPopupPolicy()
    policy.refusedByArdia(at: 100)
    var outcomes = [policy.blocked(url, isAllowed: true, at: 100.1), policy.blocked(url, isAllowed: false, at: 100.2)]
    policy.documentChanged()
    policy.refusedByArdia(at: 200)
    outcomes.append(policy.blocked(url, isAllowed: false, at: 205))
    policy.refusedByArdia(at: 300)
    policy.documentChanged()
    outcomes.append(policy.blocked(url, isAllowed: false, at: 300.1))
    #expect(outcomes == [.ignore, .ask(url), .ask(url), .ask(url)])
  }

  @Test func `an allowed site opens without asking, even after Block on another page`() throws {
    let url = try #require(URL(string: "https://checkout.example/pay"))
    var policy = BlockedPopupPolicy()
    _ = policy.blocked(url, isAllowed: false, at: 100)
    policy.answered(allowed: false)
    let outcome = policy.blocked(url, isAllowed: true, at: 100)
    #expect(outcome == .open(url))
  }

  @Test func `session allowances are per host and profile and end with Incognito`() {
    var sites = SessionPopupSites()
    sites.allow(host: "Shop.Example", isPrivate: false)
    sites.allow(host: "secret.example", isPrivate: true)
    sites.allow(host: "", isPrivate: false)
    #expect(sites.allows(host: "shop.example", isPrivate: false))
    #expect(!sites.allows(host: "shop.example", isPrivate: true))
    #expect(!sites.allows(host: "other.example", isPrivate: false))
    #expect(!sites.allows(host: "", isPrivate: false))
    sites.forgetPrivate()
    #expect(!sites.allows(host: "secret.example", isPrivate: true))
    #expect(sites.allows(host: "shop.example", isPrivate: false))
  }

  @Test func `the pop-up question names the page and where it wants to go`() {
    let copy = PageRequestCopy.make(.popup(destination: "ads.example"), host: "news.example")
    #expect(copy.title == "“news.example” Is Trying to Open a Pop-Up")
    #expect(copy.message == "ads.example")
    #expect(copy.cancel == "Block")
    #expect(copy.confirm == "Allow")
    #expect(PageRequestCopy.make(.popup(destination: "news.example"), host: "news.example").message == nil)
    #expect(PageRequestCopy.make(.popup(destination: "x\u{202E}moc.evil"), host: "").title == "This Page Is Trying to Open a Pop-Up")
    #expect(PageRequestCopy.make(.popup(destination: "x\u{202E}moc.evil"), host: "").message == "xmoc.evil")
  }
}

@Suite struct DialogGateTests {
  @Test func `the third dialog on a page offers Block Dialogs, and blocking silences the page`() {
    var gate = DialogGate()
    var outcomes = [gate.request(), gate.request(), gate.request()]
    gate.block()
    outcomes += [gate.request(), gate.request()]
    gate.documentChanged()
    #expect(!gate.isBlocked)
    outcomes.append(gate.request())
    #expect(outcomes == [.show(offersBlock: false), .show(offersBlock: false), .show(offersBlock: true), .suppress, .suppress, .show(offersBlock: false)])
  }

  @Test func `a dialog from an embedded frame names that frame, and an anonymous frame gets none`() {
    #expect(DialogGate.shownHost(frameHost: "news.example", isMainFrame: true) == "news.example")
    #expect(DialogGate.shownHost(frameHost: "", isMainFrame: true) == "")
    #expect(DialogGate.shownHost(frameHost: "ads.example", isMainFrame: false) == "ads.example")
    #expect(DialogGate.shownHost(frameHost: "", isMainFrame: false) == nil)
  }

  @Test func `only dialogs carry Block Dialogs`() throws {
    #expect(PageRequestCopy.make(.alert(message: "x"), host: "a.com", offersBlock: true).alternative == "Block Dialogs")
    #expect(PageRequestCopy.make(.confirm(message: "x"), host: "a.com", offersBlock: true).alternative == "Block Dialogs")
    #expect(PageRequestCopy.make(.prompt(message: "x", defaultText: ""), host: "a.com", offersBlock: true).alternative == "Block Dialogs")
    #expect(PageRequestCopy.make(.alert(message: "x"), host: "a.com").alternative == nil)
    #expect(PageRequestCopy.make(.location, host: "a.com", offersBlock: true).alternative == nil)
  }
}
