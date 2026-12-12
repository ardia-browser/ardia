nonisolated public enum DeckOrder {
  public static func merge(shown: [String], live: [String]) -> [String] {
    let alive = Set(live)
    var next = shown.filter { alive.contains($0) }
    var known = Set(next)
    for (offset, id) in live.enumerated() where !known.contains(id) {
      var at = next.endIndex
      for later in live[(offset + 1)...] {
        if let found = next.firstIndex(of: later) {
          at = found
          break
        }
      }
      next.insert(id, at: at)
      known.insert(id)
    }
    return next
  }

  public static func moving(_ id: String, before: String?, in order: [String]) -> [String] {
    guard order.contains(id), before != id else { return order }
    var next = order.filter { $0 != id }
    let at = before.flatMap { next.firstIndex(of: $0) } ?? next.endIndex
    next.insert(id, at: at)
    return next
  }
}
