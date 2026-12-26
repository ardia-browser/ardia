import Testing

final class PageTurns {
  static let shared = PageTurns(slots: 2)
  let slots: Int
  private var free: Int
  private var waiting: [(needs: Int, start: CheckedContinuation<Void, Never>)] = []

  init(slots: Int) {
    self.slots = slots
    free = slots
  }

  static func hold(alone: Bool, _ body: @concurrent @Sendable () async throws -> Void) async throws {
    let needs = alone ? shared.slots : 1
    await shared.take(needs)
    defer { shared.giveBack(needs) }
    try await body()
  }

  func take(_ needs: Int) async {
    if waiting.isEmpty, free >= needs {
      free -= needs
      return
    }
    await withCheckedContinuation { waiting.append((needs, $0)) }
  }

  func giveBack(_ count: Int) {
    free += count
    while let next = waiting.first, free >= next.needs {
      waiting.removeFirst()
      free -= next.needs
      next.start.resume()
    }
  }
}

struct PageTurn: SuiteTrait, TestScoping {
  let isAlone: Bool

  func provideScope(for test: Test, testCase: Test.Case?, performing function: @concurrent @Sendable () async throws -> Void) async throws {
    try await PageTurns.hold(alone: isAlone, function)
  }
}

extension Trait where Self == PageTurn {
  static var loadsPages: PageTurn { PageTurn(isAlone: false) }
  static var clearsWebsiteData: PageTurn { PageTurn(isAlone: true) }
}
