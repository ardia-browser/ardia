nonisolated public enum DeckConfirmation: Hashable, Sendable, Identifiable {
  case closeAll(count: Int)
  case closeIncognito

  public var id: String {
    switch self {
    case .closeAll(let count): "closeAll:\(count)"
    case .closeIncognito: "closeIncognito"
    }
  }

  public var title: String {
    switch self {
    case .closeAll(let count): count == 1 ? "Close 1 Tab?" : "Close \(count) Tabs?"
    case .closeIncognito: "Close Incognito Tabs?"
    }
  }

  public var message: String {
    switch self {
    case .closeAll: "Incognito tabs aren’t saved. Other tabs stay in your Archive."
    case .closeIncognito: "Their pages, cookies and history are cleared."
    }
  }

  public var button: String {
    switch self {
    case .closeAll(let count): count == 1 ? "Close Tab" : "Close All Tabs"
    case .closeIncognito: "Close Incognito Tabs"
    }
  }
}
