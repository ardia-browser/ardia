import ArdiaDesign
import Foundation
import Testing
@testable import ArdiaShell

struct AddressEditingTests {
  nonisolated static let stored = "https://xn--blbr-roah.dk/opskrifter?side=2"
  nonisolated static let readable = "https://blåbær.dk/opskrifter?side=2"
  nonisolated static let lookalike = "https://xn--ggle-graa.com/"

  let model = AppModel(core: PreviewCoreServices(readableUrls: [stored: readable]), haptics: Haptics(recordsPlayed: true))

  @Test(arguments: [(stored, readable), (lookalike, lookalike), ("", "")])
  func `editing an address opens search with its readable form`(url: String, shown: String) {
    model.editAddress(url, incognito: false)
    #expect(model.shell.search == SearchSession(anchor: .address, query: shown))
  }

  @Test func `text handed to search stays as it was entered`() {
    model.send(.openSearch(SearchSession(anchor: .address, query: Self.stored)))
    #expect(model.shell.search?.query == Self.stored)
  }

  @Test func `every page address reaches search through editAddress`() throws {
    let iphone = URL(filePath: #filePath).deletingLastPathComponent().appending(path: "../../..").standardizedFileURL
    var queries: [String] = []
    for folder in ["ArdiaUI/Sources", "ArdiaRuntime/Sources"] {
      let files = try #require(FileManager.default.enumerator(at: iphone.appending(path: folder), includingPropertiesForKeys: nil))
      for case let file as URL in files where file.pathExtension == "swift" {
        for match in try String(contentsOf: file, encoding: .utf8).matches(of: /SearchSession\(anchor: [^,]+, query: ([^,]+),/) {
          queries.append("\(file.lastPathComponent): \(match.1)")
        }
      }
    }
    #expect(queries.sorted() == [
      "AppModel.swift: core.readableUrl(url)",
      "AppModel.swift: query",
      "AppModel.swift: search.query",
      "BrowsingRoot.swift: String(text.prefix(2048))",
    ])
  }
}
