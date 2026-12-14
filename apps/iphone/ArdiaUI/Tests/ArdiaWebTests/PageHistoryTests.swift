import Foundation
import Testing
@testable import ArdiaWeb

@Suite struct PageHistoryTests {
  private func page(_ index: Int, title: String? = nil) -> (url: URL, title: String?) {
    (URL(string: "https://www.example\(index).com/a")!, title ?? "Page \(index)")
  }

  @Test func `back lists the nearest page first with negative offsets and forward counts up`() {
    let history = PageHistory(visitedBack: [page(1), page(2), page(3)], visitedForward: [page(5), page(6)])
    #expect(history.back.map(\.title) == ["Page 3", "Page 2", "Page 1"])
    #expect(history.back.map(\.offset) == [-1, -2, -3])
    #expect(history.forward.map(\.title) == ["Page 5", "Page 6"])
    #expect(history.forward.map(\.offset) == [1, 2])
  }

  @Test func `long histories stop at the limit and untitled pages show their host`() {
    let history = PageHistory(visitedBack: (0..<40).map { page($0) }, visitedForward: [page(7, title: " \u{202E}\n")])
    #expect(history.back.count == PageHistory.limit)
    #expect(history.back.first?.offset == -1)
    #expect(history.back.first?.title == "Page 39")
    #expect(history.back.last?.offset == -PageHistory.limit)
    #expect(history.forward.first?.title == "example7.com")
  }
}
