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
    #expect(try FileManager.default.contentsOfDirectory(atPath: directory.path(percentEncoded: false)) == ["link-key"])
  }

  @Test func `readers racing to make the key all end up with the stored one`() async throws {
    defer { try? FileManager.default.removeItem(at: directory) }
    let folder = directory
    let keys = await withTaskGroup(of: String?.self) { group in
      for _ in 0..<16 { group.addTask { SystemLinkKey.stored(in: folder) } }
      return await group.reduce(into: Set<String?>()) { $0.insert($1) }
    }
    #expect(keys == [SystemLinkKey.stored(in: folder)])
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

  @Test func `no key on this device means no link is trusted`() throws {
    #expect(!SystemLinkKey.isSigned(SystemLink.voiceSearch.url(signedWith: "abc"), by: nil))
  }
}
