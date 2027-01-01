nonisolated struct StoppedHistoryRepair: Hashable, Sendable {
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

  mutating func loadingEnded(stillLoading: Bool) -> Bool {
    guard isWaiting, !stillLoading else { return false }
    isWaiting = false
    return true
  }

  mutating func cleared() {
    isWaiting = false
  }
}
