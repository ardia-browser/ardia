nonisolated public enum DeckSide: String, Hashable, Sendable, CaseIterable {
  case normal
  case incognito

  public var isIncognito: Bool { self == .incognito }

  public var toggled: DeckSide { self == .normal ? .incognito : .normal }
}

nonisolated public enum DeckSegment: Hashable, Sendable {
  case incognito
  case normal
  case groups

  public var isIncognito: Bool { self == .incognito }
}
