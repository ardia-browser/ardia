nonisolated struct StoppedHistoryRepair: Hashable, Sendable {
  enum End: Hashable, Sendable {
    case none, repair, runWithoutRepair
  }

  private(set) var isWaiting = false

  mutating func stopSent(wasLoading: Bool, stillLoading: Bool, isDropped: Bool) -> Bool {
    guard !isDropped else {
      isWaiting = false
      return false
    }
    guard wasLoading || isWaiting else { return false }
    isWaiting = stillLoading
    return !stillLoading
  }

  mutating func loadingEnded(stillLoading: Bool, isDropped: Bool) -> End {
    guard isWaiting else { return .none }
    if isDropped {
      isWaiting = false
      return .runWithoutRepair
    }
    guard !stillLoading else { return .none }
    isWaiting = false
    return .repair
  }

  mutating func cleared() {
    isWaiting = false
  }
}
