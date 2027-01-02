import ArdiaShell
import ArdiaTestSupport
import Foundation
import Testing
@testable import ArdiaRuntime

struct AirTrafficStorageTests {
  @Test func `the shared core keeps an unreadable rule exactly as it was stored`() throws {
    let defaults = ScratchDefaults()
    let future = #"{ "id" : "future", "ratio" : 0.1, "big" : 1e999, "condition" : {"header":{}} }"#
    let readable = #"{"id":"a","enabled":true,"condition":{"anyLink":{}},"target":{"incognito":{}}}"#
    defaults.set(Data("[\(future),\(readable)]".utf8), forKey: AirTrafficStore.defaultsKey)
    let store = AirTrafficStore(defaults: defaults, matcher: LiveAirTrafficMatcher())
    #expect(store.rules.map(\.id) == ["a"])
    store.remove(ids: ["a"])
    #expect(defaults.data(forKey: AirTrafficStore.defaultsKey) == Data("[\(future)]".utf8))
  }

  @Test func `the preview matcher splits stored text like the shared core`() {
    for text in ["", " ", "[]", "nope", "{broken", "[1] 2", #"{"id":"a"}"#, #"[{"id":"a"},null,7,"x"]"#] {
      #expect(SimpleAirTrafficMatcher().storedEntries(in: text) == LiveAirTrafficMatcher().storedEntries(in: text))
    }
  }
}
