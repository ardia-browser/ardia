import CoreTransferable
import Foundation
import Testing

@testable import ArdiaSystem

struct TabTransferTests {
  @Test func theVisiblePageHandsOverItsCleanLinkAndTitle() async throws {
    let tab = TabEntity(id: "t1", title: "A \u{202E}Story", url: URL(string: "https://user:pw@example.com/story#top"), lastActiveMs: 1)
    let link = try tab.sharedURL()
    #expect(link.absoluteString == WebLink.clean("https://user:pw@example.com/story#top"))
    #expect(try tab.sharedText() == "A Story\n\(link.absoluteString)")
    #expect(tab.isShareable)
  }

  @Test func privateAndNonWebTabsHandOverNothing() {
    let secret = TabEntity(id: "t2", title: "Secret", url: URL(string: "https://example.com/private"), lastActiveMs: 1)
    secret.isPrivate = true
    let file = TabEntity(id: "t3", title: "File", url: URL(string: "file:///etc/hosts"), lastActiveMs: 1)
    let blank = TabEntity(id: "t4", title: "New Tab", url: nil, lastActiveMs: 1)
    for tab in [secret, file, blank] {
      #expect(!tab.isShareable)
      #expect(throws: TabExportFailure.notWebPage) { try tab.sharedURL() }
    }
  }
}
