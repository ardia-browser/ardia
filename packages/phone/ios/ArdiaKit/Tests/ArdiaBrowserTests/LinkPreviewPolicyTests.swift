import Foundation
import Testing
@testable import ArdiaBrowser

@Suite struct LinkPreviewPolicyTests {
  @Test func `initial previews allow only http and https web links`() {
    #expect(LinkPreviewPolicy.allowsInitial(URL(string: "https://example.com/article")!))
    #expect(LinkPreviewPolicy.allowsInitial(URL(string: "http://example.com/")!))
    #expect(!LinkPreviewPolicy.allowsInitial(URL(string: "file:///etc/passwd")!))
    #expect(!LinkPreviewPolicy.allowsInitial(URL(string: "javascript:alert(1)")!))
    #expect(!LinkPreviewPolicy.allowsInitial(URL(string: "vbscript:msgbox(1)")!))
    #expect(!LinkPreviewPolicy.allowsInitial(URL(string: "data:text/html,<h1>hi</h1>")!))
    #expect(!LinkPreviewPolicy.allowsInitial(URL(string: "blob:https://example.com/1234")!))
    #expect(!LinkPreviewPolicy.allowsInitial(URL(string: "about:blank")!))
    #expect(!LinkPreviewPolicy.allowsInitial(URL(string: "ardia-browse://settings")!))
    #expect(!LinkPreviewPolicy.allowsInitial(URL(string: "tel:5551234")!))
    #expect(!LinkPreviewPolicy.allowsInitial(URL(string: "mailto:a@example.com")!))
    #expect(!LinkPreviewPolicy.allowsInitial(URL(string: "https://apps.apple.com/us/app/id123")!))
  }

  @Test func `preview navigations block unsafe redirects, downloads, popups and non-web subframes`() {
    #expect(LinkPreviewPolicy.allowsNavigation(URL(string: "https://redirect.example/target")!, isMainFrame: true, hasTargetFrame: true, isDownload: false))
    #expect(!LinkPreviewPolicy.allowsNavigation(URL(string: "https://redirect.example/target")!, isMainFrame: true, hasTargetFrame: false, isDownload: false))
    #expect(!LinkPreviewPolicy.allowsNavigation(URL(string: "https://redirect.example/a.zip")!, isMainFrame: true, hasTargetFrame: true, isDownload: true))
    #expect(!LinkPreviewPolicy.allowsNavigation(URL(string: "file:///etc/passwd")!, isMainFrame: true, hasTargetFrame: true, isDownload: false))
    #expect(!LinkPreviewPolicy.allowsNavigation(URL(string: "javascript:alert(1)")!, isMainFrame: true, hasTargetFrame: true, isDownload: false))
    #expect(!LinkPreviewPolicy.allowsNavigation(URL(string: "https://apps.apple.com/us/app/id123")!, isMainFrame: true, hasTargetFrame: true, isDownload: false))
    #expect(!LinkPreviewPolicy.allowsNavigation(URL(string: "tel:5551234")!, isMainFrame: true, hasTargetFrame: true, isDownload: false))

    #expect(LinkPreviewPolicy.allowsNavigation(URL(string: "https://embed.example/frame")!, isMainFrame: false, hasTargetFrame: true, isDownload: false))
    #expect(LinkPreviewPolicy.allowsNavigation(URL(string: "about:blank")!, isMainFrame: false, hasTargetFrame: true, isDownload: false))
    #expect(LinkPreviewPolicy.allowsNavigation(URL(string: "about:srcdoc")!, isMainFrame: false, hasTargetFrame: true, isDownload: false))
    #expect(!LinkPreviewPolicy.allowsNavigation(URL(string: "javascript:alert(1)")!, isMainFrame: false, hasTargetFrame: true, isDownload: false))
    #expect(!LinkPreviewPolicy.allowsNavigation(URL(string: "file:///etc/passwd")!, isMainFrame: false, hasTargetFrame: true, isDownload: false))
    #expect(!LinkPreviewPolicy.allowsNavigation(URL(string: "data:text/html,hi")!, isMainFrame: false, hasTargetFrame: true, isDownload: false))
    #expect(!LinkPreviewPolicy.allowsNavigation(URL(string: "ardia-browse://home")!, isMainFrame: false, hasTargetFrame: true, isDownload: false))
  }

  @Test func `preview responses refuse downloads and attachment headers`() {
    let page = URL(string: "https://example.com/")
    #expect(LinkPreviewPolicy.allowsResponse(canShow: true, mainFrame: true, disposition: nil, response: page, page: page))
    #expect(LinkPreviewPolicy.allowsResponse(canShow: true, mainFrame: true, disposition: "inline", response: page, page: page))
    #expect(!LinkPreviewPolicy.allowsResponse(canShow: true, mainFrame: true, disposition: "attachment; filename=\"a.html\"", response: page, page: page))
    #expect(!LinkPreviewPolicy.allowsResponse(canShow: false, mainFrame: true, disposition: nil, response: page, page: page))
  }
}
