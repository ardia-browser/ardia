import Foundation

nonisolated public struct BarButtonsPresentation: Hashable, Sendable {
  public enum Change: Hashable, Sendable {
    case none
    case instant
    case animated
  }

  public private(set) var shown: BarButtons
  public private(set) var pending: BarButtons?
  private var hasStored: Bool

  public init(stored: BarButtons?) {
    shown = stored ?? .newTab
    hasStored = stored != nil
  }

  public func shown(before stored: BarButtons?) -> BarButtons {
    hasStored ? shown : stored ?? shown
  }

  public mutating func receive(_ stored: BarButtons?, covered: Bool) -> Change {
    guard let stored else { return .none }
    defer { hasStored = true }
    guard hasStored else {
      pending = nil
      return replace(with: stored, as: .instant)
    }
    if covered {
      pending = stored == shown ? nil : stored
      return .none
    }
    pending = nil
    return replace(with: stored, as: .animated)
  }

  public mutating func uncover() -> Change {
    guard let pending else { return .none }
    self.pending = nil
    return replace(with: pending, as: .animated)
  }

  private mutating func replace(with next: BarButtons, as change: Change) -> Change {
    guard next != shown else { return .none }
    shown = next
    return change
  }
}
