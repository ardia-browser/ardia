import Testing
@testable import ArdiaWeb

@Suite struct StoppedHistoryRepairTests {
  enum Event: CaseIterable {
    case stopSync, stopAsync, stopIdle, stopDropped, loadingEnded, loadingEndedStillLoading, loadingEndedDropped, cleared
  }

  private static func expected(_ history: [Event]) -> (isWaiting: Bool, end: StoppedHistoryRepair.End) {
    var waiting = false
    var end = StoppedHistoryRepair.End.none
    for event in history {
      end = .none
      switch event {
      case .stopSync:
        end = .repair
        waiting = false
      case .stopAsync:
        waiting = true
      case .stopIdle:
        if waiting {
          end = .repair
          waiting = false
        }
      case .stopDropped, .cleared:
        waiting = false
      case .loadingEnded:
        if waiting {
          end = .repair
          waiting = false
        }
      case .loadingEndedStillLoading:
        break
      case .loadingEndedDropped:
        if waiting {
          end = .runWithoutRepair
          waiting = false
        }
      }
    }
    return (waiting, end)
  }

  private static func walk(_ repair: StoppedHistoryRepair, _ history: [Event], left: Int, seen: inout Int) {
    seen += 1
    let want = expected(history)
    if repair.isWaiting != want.isWaiting { Issue.record("wrong waiting state after \(history)") }
    guard left > 0 else { return }
    for event in Event.allCases {
      var next = repair
      let end: StoppedHistoryRepair.End = switch event {
      case .stopSync: next.stopSent(wasLoading: true, stillLoading: false, isDropped: false) ? .repair : .none
      case .stopAsync: next.stopSent(wasLoading: true, stillLoading: true, isDropped: false) ? .repair : .none
      case .stopIdle: next.stopSent(wasLoading: false, stillLoading: false, isDropped: false) ? .repair : .none
      case .stopDropped: next.stopSent(wasLoading: true, stillLoading: true, isDropped: true) ? .repair : .none
      case .loadingEnded: next.loadingEnded(stillLoading: false, isDropped: false)
      case .loadingEndedStillLoading: next.loadingEnded(stillLoading: true, isDropped: false)
      case .loadingEndedDropped: next.loadingEnded(stillLoading: true, isDropped: true)
      case .cleared:
        {
          next.cleared()
          return .none
        }()
      }
      let nextWant = expected(history + [event])
      if end != nextWant.end { Issue.record("wrong end decision for \(event) after \(history)") }
      walk(next, history + [event], left: left - 1, seen: &seen)
    }
  }

  @Test func `every order of async, sync, and dropped stops repairs or releases once when loading ends`() {
    var seen = 0
    Self.walk(StoppedHistoryRepair(), [], left: 5, seen: &seen)
    #expect(seen == 37_449)
  }
}
