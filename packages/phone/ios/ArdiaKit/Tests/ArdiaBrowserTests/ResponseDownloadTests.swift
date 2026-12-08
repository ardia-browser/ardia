import Foundation
import Testing
@testable import ArdiaBrowser

@Suite struct ResponseDownloadTests {
  let page = URL(string: "https://files.example/reports")

  @Test func `a response the page can't show downloads, in any frame`() {
    #expect(ResponseDownload.wanted(canShow: false, mainFrame: true, disposition: nil, response: URL(string: "https://files.example/a.zip"), page: page))
    #expect(ResponseDownload.wanted(canShow: false, mainFrame: false, disposition: nil, response: URL(string: "https://ads.example/a.zip"), page: page))
  }

  @Test func `an attachment the page opens itself downloads`() {
    #expect(ResponseDownload.wanted(canShow: true, mainFrame: true, disposition: "attachment; filename=\"a.pdf\"", response: URL(string: "https://other.example/a.pdf"), page: page))
  }

  @Test func `an attachment in a frame from the page's own site downloads, as a hidden frame download`() {
    #expect(ResponseDownload.wanted(canShow: true, mainFrame: false, disposition: " Attachment; filename=\"a.pdf\"", response: URL(string: "https://FILES.example/fast/a.pdf"), page: page))
  }

  @Test func `an attachment in a frame from another site shows in the frame instead of downloading`() {
    #expect(!ResponseDownload.wanted(canShow: true, mainFrame: false, disposition: "attachment", response: URL(string: "https://ads.example/a.pdf"), page: page))
    #expect(!ResponseDownload.wanted(canShow: true, mainFrame: false, disposition: "attachment", response: nil, page: page))
  }

  @Test func `a response that is inline stays on the page`() {
    #expect(!ResponseDownload.wanted(canShow: true, mainFrame: true, disposition: "inline", response: page, page: page))
    #expect(!ResponseDownload.wanted(canShow: true, mainFrame: true, disposition: nil, response: page, page: page))
  }

  @Test func `the prompt names the file the server suggests`() {
    #expect(ResponseDownload.shownName(suggested: "Report Q3.pdf", url: URL(string: "https://files.example/d?id=7")) == "Report Q3.pdf")
  }

  @Test func `without a suggested name the prompt uses the link's last path part, decoded`() {
    #expect(ResponseDownload.shownName(suggested: nil, url: URL(string: "https://files.example/a/My%20Notes.zip")) == "My Notes.zip")
    #expect(ResponseDownload.shownName(suggested: "  ", url: URL(string: "https://files.example/")) == "files.example")
  }

  @Test func `a site can't put line breaks, control characters or a right-to-left override in the prompt`() {
    #expect(ResponseDownload.shownName(suggested: "a\nb\u{202E}c.txt", url: nil) == "abc.txt")
    #expect(ResponseDownload.shownName(suggested: "a\u{0007}b.txt", url: nil) == "ab.txt")
  }

  @Test func `a long name is shortened and keeps its extension`() {
    let name = ResponseDownload.shownName(suggested: String(repeating: "x", count: 200) + ".dmg", url: nil)
    #expect(name.count == ResponseDownload.longestShownName)
    #expect(name.hasSuffix("….dmg"))
  }
}

@Suite struct FailedLoadTests {
  let previous = URL(string: "https://previous.example/")

  @Test func `a load that fails before commit retries the address that failed, not the page before it`() {
    let error = NSError(domain: NSURLErrorDomain, code: NSURLErrorCannotConnectToHost, userInfo: [NSURLErrorFailingURLErrorKey: URL(string: "https://failed.example/a")!])
    #expect(FailedLoad.address(of: error, provisional: true, committed: previous) == URL(string: "https://failed.example/a"))
  }

  @Test func `a load that fails after commit retries the committed page`() {
    let error = NSError(domain: NSURLErrorDomain, code: NSURLErrorNetworkConnectionLost, userInfo: [NSURLErrorFailingURLErrorKey: URL(string: "https://cdn.example/x.js")!])
    #expect(FailedLoad.address(of: error, provisional: false, committed: previous) == previous)
  }
}
