import Foundation

nonisolated struct StoppedLoad: Hashable, Sendable {
  private enum Stage: Hashable, Sendable {
    case idle, provisional, handedOver, committed, stoppedRedirect, finishedStillLoading
  }

  private var stage = Stage.idle
  private var isStopped = false
  private var isNewerAsked = false
  private(set) var owesRepair = false

  var isDropped: Bool { stage == .stoppedRedirect || stage == .finishedStillLoading }
  var showsCommitted: Bool { isDropped || (stage == .committed && !isNewerAsked) }
  private var isUnreached: Bool { stage == .provisional || stage == .handedOver || stage == .stoppedRedirect }
  var owesStop: Bool { stage == .handedOver && isStopped }

  private static let currentItemPrefix = Data("Ardia.currentItem.1\0".utf8)

  func savedState(_ state: Data) -> Data {
    stage == .stoppedRedirect ? Self.currentItemPrefix + state : state
  }

  static func restoration(of data: Data) -> (state: Data, useCurrentItem: Bool) {
    guard data.starts(with: currentItemPrefix) else { return (data, false) }
    return (Data(data.dropFirst(currentItemPrefix.count)), true)
  }

  mutating func started() -> Bool {
    let hadCommitted = isDropped || stage == .committed
    settled()
    stage = .provisional
    return hadCommitted
  }

  mutating func committed() -> Bool {
    defer {
      stage = .committed
      owesRepair = false
    }
    return isDropped
  }

  mutating func finished(stillLoading: Bool) -> Bool {
    guard stage == .committed else { return false }
    stage = stillLoading && !isNewerAsked ? .finishedStillLoading : .idle
    return isDropped
  }

  mutating func progressFilled() -> Bool {
    if stage == .provisional { stage = .handedOver }
    return owesStop
  }

  mutating func loadAsked() {
    isStopped = false
    isNewerAsked = true
    owesRepair = false
  }

  mutating func pageAsked() {
    owesRepair = false
  }

  mutating func loadingEnded() -> Bool {
    defer { owesRepair = false }
    return owesRepair
  }

  mutating func failed() {
    let owed = owesRepair
    settled()
    owesRepair = owed
  }

  mutating func stopPressed() {
    isStopped = stage != .idle
    isNewerAsked = false
  }

  mutating func stopSent(stillLoading: Bool) -> Bool {
    owesRepair = stillLoading && (owesRepair || isUnreached)
    if !stillLoading, !isDropped { settled() }
    guard stillLoading, owesStop else { return false }
    stage = .stoppedRedirect
    return true
  }

  @discardableResult
  mutating func settled() -> Bool {
    let wasDropped = isDropped
    self = StoppedLoad()
    return wasDropped
  }
}
