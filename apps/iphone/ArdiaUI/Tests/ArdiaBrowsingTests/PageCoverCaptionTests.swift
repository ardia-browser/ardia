import Testing
@testable import ArdiaBrowsing

@Suite struct PageCoverCaptionTests {
  @Test(arguments: [
    ("Stored", "Core", "Page", "Stored"),
    (nil, "Core", "Page", "Core"),
    ("", "", "Page", "Page"),
    (nil, "", "", "example.com"),
  ] as [(String?, String, String, String)])
  func `the cover reads the deck card's title first and the host last`(stored: String?, core: String, page: String, expected: String) {
    let caption = PageCoverCaption(stored: stored, coreTitle: core, pageTitle: page, host: "example.com")
    #expect(caption.title == expected)
    #expect(caption.host == "example.com")
  }
}
