import CoreGraphics
import Foundation

public struct PageSwipeChain<Item: Equatable & Sendable>: Equatable, Sendable {
  public struct PendingNavigation: Equatable, Sendable {
    public let target: Item
    public let from: Item
    public let committedDocuments: Int
    public let sameDocumentNavigations: Int

    public init(target: Item, from: Item, committedDocuments: Int, sameDocumentNavigations: Int) {
      self.target = target
      self.from = from
      self.committedDocuments = committedDocuments
      self.sameDocumentNavigations = sameDocumentNavigations
    }
  }

  public struct SettlingCommit: Equatable, Sendable {
    public let direction: SwipeNavigationDirection
    public let isPastHistory: Bool
    public let target: Item?

    public init(direction: SwipeNavigationDirection, isPastHistory: Bool, target: Item?) {
      self.direction = direction
      self.isPastHistory = isPastHistory
      self.target = target
    }
  }

  public enum Availability: Equatable, Sendable {
    case directionalHistory
    case history(index: Int, item: Item)
    case pastHistory
    case blocked
  }

  public var pending: PendingNavigation?
  public var settling: SettlingCommit?

  public init(pending: PendingNavigation? = nil, settling: SettlingCommit? = nil) {
    self.pending = pending
    self.settling = settling
  }

  public mutating func reset() {
    pending = nil
    settling = nil
  }

  public mutating func recordNavigation(
    to target: Item,
    from current: Item,
    committedDocuments: Int,
    sameDocumentNavigations: Int
  ) {
    if target == current {
      pending = nil
    } else {
      pending = PendingNavigation(
        target: target,
        from: current,
        committedDocuments: committedDocuments,
        sameDocumentNavigations: sameDocumentNavigations
      )
    }
  }

  public func logicalIndex(
    in items: [Item],
    currentIndex: Int,
    committedDocuments: Int,
    sameDocumentNavigations: Int
  ) -> Int? {
    guard items.indices.contains(currentIndex) else { return nil }
    let current = items[currentIndex]
    if let pending,
       pending.committedDocuments == committedDocuments,
       pending.sameDocumentNavigations == sameDocumentNavigations,
       pending.from == current,
       pending.target != current,
       let pendingIndex = items.firstIndex(of: pending.target) {
      return pendingIndex
    }
    return currentIndex
  }

  public func availability(
    for direction: SwipeNavigationDirection,
    items: [Item],
    currentIndex: Int,
    fallbackCanGoBack: Bool,
    fallbackCanGoForward: Bool,
    closesPastBack: Bool,
    reopensPastForward: Bool,
    committedDocuments: Int,
    sameDocumentNavigations: Int
  ) -> Availability {
    if let settling, settling.isPastHistory { return .blocked }
    let allowsPast = direction == .back ? closesPastBack : reopensPastForward
    if items.indices.contains(currentIndex) {
      let projected = logicalIndex(
        in: items,
        currentIndex: currentIndex,
        committedDocuments: committedDocuments,
        sameDocumentNavigations: sameDocumentNavigations
      ) ?? currentIndex
      let isChaining = settling != nil || projected != currentIndex
      guard isChaining else {
        let canStep = direction == .back ? fallbackCanGoBack : fallbackCanGoForward
        if canStep { return .directionalHistory }
        return allowsPast ? .pastHistory : .blocked
      }
      var base = projected
      if let settling {
        if let target = settling.target, let targetIndex = items.firstIndex(of: target) {
          base = targetIndex
        } else {
          let stepped = base + (settling.direction == .back ? -1 : 1)
          if items.indices.contains(stepped) { base = stepped }
        }
      }
      let next = base + (direction == .back ? -1 : 1)
      if items.indices.contains(next) {
        return .history(index: next, item: items[next])
      }
      return allowsPast ? .pastHistory : .blocked
    }
    if settling != nil { return .blocked }
    let hasFallback = direction == .back ? fallbackCanGoBack : fallbackCanGoForward
    if hasFallback { return .directionalHistory }
    return allowsPast ? .pastHistory : .blocked
  }

  public static func direction(
    translation: CGPoint,
    velocity: CGPoint,
    decideDistance: CGFloat = 10,
    axisRatio: CGFloat = 1.6
  ) -> SwipeNavigationDirection? {
    guard translation.x.isFinite, translation.y.isFinite, velocity.x.isFinite, velocity.y.isFinite else { return nil }
    let vector = hypot(translation.x, translation.y) >= decideDistance ? translation : velocity
    guard abs(vector.x) > abs(vector.y) * axisRatio, vector.x != 0 else { return nil }
    return vector.x > 0 ? .back : .forward
  }

  public static func shouldCommit(
    translation: CGFloat,
    velocity: CGFloat,
    direction: SwipeNavigationDirection,
    ended: Bool,
    commitDistance: CGFloat,
    flickDistance: CGFloat
  ) -> Bool {
    guard ended, translation.isFinite, velocity.isFinite else { return false }
    let signed = direction == .back ? translation : -translation
    let signedVelocity = direction == .back ? velocity : -velocity
    return signed > commitDistance && signedVelocity > -50 || signed > flickDistance && signedVelocity > 600
  }

  public static func settleInitialVelocity(
    velocity: CGFloat,
    progress: CGFloat,
    width: CGFloat,
    commit: Bool,
    maxVelocity: CGFloat = 6
  ) -> CGFloat {
    guard velocity.isFinite, progress.isFinite, width.isFinite else { return 0 }
    let clampedProgress = min(max(progress, 0), 1)
    let clampedWidth = max(width, 1)
    let remaining = max((commit ? 1 - clampedProgress : clampedProgress) * clampedWidth, 1)
    return min(abs(velocity) / remaining, maxVelocity)
  }

  public static func paintGrace(remaining: Duration, firstPaintGrace: Duration) -> Duration {
    guard remaining > .zero else { return .zero }
    return min(firstPaintGrace, remaining)
  }
}
