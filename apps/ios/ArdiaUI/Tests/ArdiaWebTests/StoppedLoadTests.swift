import Foundation
import Testing
@testable import ArdiaWeb

@Suite struct StoppedLoadTests {
  enum Event: CaseIterable {
    case started, progressFilled, stopStillLoading, stopEnded, loadAsked, settled, committed, finished, finishedStillLoading

    static let beforeCommit: [Event] = [.started, .progressFilled, .stopStillLoading, .stopEnded, .loadAsked, .settled]
  }

  struct Seen {
    var dropped = false
    var owes = false
    var arriving = false
    var showsCommitted = false
    var useCurrentItem = false
  }

  static func expected(_ history: [Event]) -> Seen {
    let start = history.lastIndex(of: .started)
    let load = Array(history[(start.map { $0 + 1 } ?? 0)...])
    if let commit = load.lastIndex(of: .committed) { return expected(load, from: commit + 1) }
    guard start != nil else { return Seen() }
    let filled = load.firstIndex(of: .progressFilled) ?? load.count
    let lost = load.indices.first { $0 > filled && load[$0] == .stopStillLoading }
    let isOver = load.indices.contains { load[$0] == .settled || (load[$0] == .stopEnded && $0 < lost ?? load.count) }
    let asked = load.lastIndex(of: .loadAsked) ?? 0
    let owes = filled < load.count && lost == nil && load.indices.contains { $0 >= asked && $0 < filled && load[$0] == .stopStillLoading }
    let dropped = !isOver && lost != nil
    return Seen(dropped: dropped, owes: !isOver && owes, showsCommitted: dropped, useCurrentItem: dropped)
  }

  static func expected(_ load: [Event], from commit: Int) -> Seen {
    let end = load[commit...].firstIndex { [.finished, .finishedStillLoading, .stopEnded, .settled].contains($0) } ?? load.count
    let isNewerAsked = load[..<end].last { [.loadAsked, .stopStillLoading, .stopEnded, .settled].contains($0) } == .loadAsked
    guard end < load.count else { return Seen(arriving: true, showsCommitted: !isNewerAsked) }
    let isLeftover = load[end] == .finishedStillLoading && !isNewerAsked && !load[end...].contains(.settled)
    return Seen(dropped: isLeftover, showsCommitted: isLeftover)
  }

  static func walk(_ load: StoppedLoad, _ history: [Event], of events: [Event], left: Int, seen: inout Int) {
    seen += 1
    let now = expected(history)
    if load.isDropped != now.dropped || load.owesStop != now.owes || load.showsCommitted != now.showsCommitted { Issue.record("wrong after \(history)") }
    let state = Data([0, 1, 255])
    let saved = load.savedState(state)
    let restored = StoppedLoad.restoration(of: saved)
    if restored.state != state || restored.useCurrentItem != now.useCurrentItem || (!now.useCurrentItem && saved != state) {
      Issue.record("wrong session after \(history)")
    }
    guard left > 0 else { return }
    for event in events {
      var next = load
      let isRight = switch event {
      case .started: next.started() == (now.dropped || now.arriving)
      case .progressFilled: next.progressFilled() == next.owesStop
      case .loadAsked: asksForLoad(&next) == load.isDropped && !next.owesStop
      case .settled: next.settled() == load.isDropped && next == StoppedLoad()
      case .committed: next.committed() == load.isDropped
      case .finished, .finishedStillLoading: next.finished(stillLoading: event == .finishedStillLoading) == (next.isDropped && !load.isDropped)
      case .stopStillLoading, .stopEnded: stop(&next, stillLoading: event == .stopStillLoading) == (next.isDropped && !load.isDropped)
      }
      if !isRight { Issue.record("wrong answer to \(event) after \(history)") }
      walk(next, history + [event], of: events, left: left - 1, seen: &seen)
    }
  }

  enum Turn: CaseIterable {
    case started, progressFilled, committed, finished, failed, failureShown, stopStillLoading, stopEnded, loadAsked, pageAsked, loadingEnded
  }

  struct Debt {
    var isUnreached = false
    var isFilled = false
    var isDropped = false
    var isOwed = false

    mutating func see(_ turn: Turn) -> Bool {
      let owed = isOwed
      switch turn {
      case .started: self = Debt(isUnreached: true)
      case .progressFilled: isFilled = isFilled || isUnreached
      case .committed, .failureShown: self = Debt()
      case .failed: self = Debt(isOwed: owed)
      case .finished: break
      case .stopStillLoading:
        isOwed = owed || isUnreached
        isDropped = isDropped || isUnreached && isFilled
      case .stopEnded: self = isDropped ? Debt(isUnreached: true, isFilled: isFilled, isDropped: true) : Debt()
      case .loadAsked, .pageAsked, .loadingEnded: isOwed = false
      }
      return turn == .loadingEnded && owed
    }
  }

  static func take(_ turn: Turn, _ load: inout StoppedLoad) -> Bool {
    switch turn {
    case .started: _ = load.started()
    case .progressFilled: _ = load.progressFilled()
    case .committed: _ = load.committed()
    case .finished: _ = load.finished(stillLoading: false)
    case .failed: load.failed()
    case .failureShown: load.settled()
    case .stopStillLoading: _ = stop(&load, stillLoading: true)
    case .stopEnded: _ = stop(&load, stillLoading: false)
    case .loadAsked: load.loadAsked()
    case .pageAsked: load.pageAsked()
    case .loadingEnded: return load.loadingEnded()
    }
    return false
  }

  static func walkDebt(_ load: StoppedLoad, _ debt: Debt, _ history: [Turn], left: Int, seen: inout Int, repairs: inout Int) {
    seen += 1
    guard left > 0 else { return }
    for turn in Turn.allCases {
      var next = load, expected = debt
      let repaired = take(turn, &next), due = expected.see(turn)
      if repaired != due || next.owesRepair != expected.isOwed { Issue.record("wrong repair at \(turn) after \(history)") }
      if repaired { repairs += 1 }
      walkDebt(next, expected, history + [turn], left: left - 1, seen: &seen, repairs: &repairs)
    }
  }

  @Test func `history is repaired once when a stopped load that showed no page ends, and never over anything newer`() {
    var seen = 0, repairs = 0
    Self.walkDebt(StoppedLoad(), Debt(), [], left: 5, seen: &seen, repairs: &repairs)
    #expect(seen == 177_156)
    #expect(repairs == 305)
  }

  static func asksForLoad(_ load: inout StoppedLoad) -> Bool {
    load.loadAsked()
    return load.isDropped
  }

  static func stop(_ load: inout StoppedLoad, stillLoading: Bool) -> Bool {
    load.stopPressed()
    return load.stopSent(stillLoading: stillLoading)
  }

  @Test func `every order of events ends only a load WebKit let go`() {
    var seen = 0
    Self.walk(StoppedLoad(), [], of: Event.beforeCommit, left: 6, seen: &seen)
    #expect(seen == 55_987)
    seen = 0
    Self.walk(StoppedLoad(), [], of: Event.allCases, left: 5, seen: &seen)
    #expect(seen == 66_430)
  }
}
