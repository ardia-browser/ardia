import Foundation
import Testing

@testable import ArdiaDesign

struct SystemLinkKeyTests {
  let directory = URL.temporaryDirectory.appending(path: "SystemLinkKeyTests-\(UUID().uuidString)", directoryHint: .isDirectory)

  @Test func `the first reader makes one key and every later reader, in any process, gets the same one`() throws {
    defer { try? FileManager.default.removeItem(at: directory) }
    let first = try #require(SystemLinkKey.stored(in: directory))
    #expect(first.count == 64)
    #expect(SystemLinkKey.stored(in: directory) == first)
    #expect(try FileManager.default.contentsOfDirectory(atPath: directory.path(percentEncoded: false)).sorted() == [".link-key.lock", "link-key"])
  }

  @Test(arguments: [false, true])
  func `racing readers agree on the key after creation or repair`(damaged: Bool) async throws {
    defer { try? FileManager.default.removeItem(at: directory) }
    let folder = directory
    if damaged {
      try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
      try Data("damaged".utf8).write(to: folder.appending(path: "link-key"))
    }
    let keys = await withTaskGroup(of: String?.self) { group in
      for _ in 0..<16 { group.addTask { SystemLinkKey.stored(in: folder) } }
      return await group.reduce(into: Set<String?>()) { $0.insert($1) }
    }
    let stored = try #require(SystemLinkKey.stored(in: folder))
    #expect(keys == [stored])
  }

  @Test func `a damaged key file is replaced instead of trusting it`() throws {
    defer { try? FileManager.default.removeItem(at: directory) }
    try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
    try Data("guess".utf8).write(to: directory.appending(path: "link-key"))
    let key = try #require(SystemLinkKey.stored(in: directory))
    #expect(key != "guess")
    #expect(SystemLinkKey.stored(in: directory) == key)
  }

  @Test(arguments: [SystemLink.voiceSearch, .incognito, .search(query: "red pandas"), .search(query: nil)])
  func `a link Ardia signs still parses to itself and carries the key`(link: SystemLink) throws {
    let key = String(repeating: "ab", count: 32)
    let signed = link.url(signedWith: key)
    #expect(SystemLink(signed) == link)
    #expect(SystemLinkKey.isSigned(signed, by: key))
  }

  @Test(arguments: [
    "ardia://voice",
    "ardia://voice?key=",
    "ardia://voice?key=abab",
    "ardia://voice?key=\(String(repeating: "ab", count: 31))abac",
    "ardia://voice?key=\(String(repeating: "ab", count: 32))&key=\(String(repeating: "ab", count: 32))",
  ])
  func `a link without the exact key once is not Ardia's own`(text: String) throws {
    #expect(!SystemLinkKey.isSigned(try #require(URL(string: text)), by: String(repeating: "ab", count: 32)))
  }

  @Test func `UTF-8 link bytes and UTF-16 text cutoffs keep whole scalars`() throws {
    let prefix = "https://example.com/"
    let full = prefix + String(repeating: "a", count: SystemInputLimits.longestLink - prefix.utf8.count - 7) + "界🦦"
    #expect(SystemInputLimits.fitsLink(full))
    #expect(!SystemInputLimits.fitsLink(full + "a"))
    #expect(!SystemInputLimits.fitsLink(prefix + String(repeating: "界", count: 12_000)))
    #expect(SystemInputLimits.pageTitle(String(repeating: "a", count: 1025)).utf16.count == 1024)
    let title = String(repeating: "界", count: 1023)
    #expect(SystemInputLimits.pageTitle(title + "🦦") == title)
    #expect(SystemInputLimits.pageTitle(String(repeating: "🦦", count: 513)).utf16.count == 1024)

    let query = String(repeating: "界", count: SystemInputLimits.longestQuery - 1)
    let link = SystemInputLimits.sharedSearch(query + String(repeating: "🦦", count: 4000))
    let key = String(repeating: "ab", count: 32)
    let signed = link.url(signedWith: key)
    #expect(SystemInputLimits.fitsLink(signed.absoluteString))
    #expect(SystemLink(signed) == .search(query: query))
    #expect(SystemLinkKey.isSigned(signed, by: key))
  }

  @Test func `no key on this device means no link is trusted`() throws {
    #expect(!SystemLinkKey.isSigned(SystemLink.voiceSearch.url(signedWith: "abc"), by: nil))
  }
}
