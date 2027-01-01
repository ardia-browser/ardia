import Testing
@testable import ArdiaWeb

@Suite struct StoppedHistoryRepairTests {
  enum Event: CaseIterable {
    case stopSync, stopAsync, stopIdle, stopDropped, loadingEnded, loadingEndedStillLoading, cleared
  }

  private static func expected(_ history: [Event]) -> (isWaiting: Bool, repairs: Bool) {
    var waiting = false
    var repairs = false
    for event in history {
      repairs = false
      switch event {
      case .stopSync:
        repairs = true
        waiting = false
      case .stopAsync:
        waiting = true
      case .stopIdle:
        if waiting {
          repairs = true
          waiting = false
        }
      case .stopDropped, .cleared:
        waiting = false
      case .loadingEnded:
        if waiting {
          repairs = true
          waiting = false
        }
      case .loadingEndedStillLoading:
        break
      }
    }
    return (waiting, repairs)
  }

  private static func walk(_ repair: StoppedHistoryRepair, _ history: [Event], left: Int, seen: inout Int) {
    seen += 1
    let want = expected(history)
    if repair.isWaiting != want.isWaiting { Issue.record("wrong waiting state after \(history)") }
    guard left > 0 else { return }
    for event in Event.allCases {
      var next = repair
      let repairs = switch event {
      case .stopSync: next.stopSent(wasLoading: true, stillLoading: false, isDropped: false)
      case .stopAsync: next.stopSent(wasLoading: true, stillLoading: true, isDropped: false)
      case .stopIdle: next.stopSent(wasLoading: false, stillLoading: false, isDropped: false)
      case .stopDropped: next.stopSent(wasLoading: true, stillLoading: true, isDropped: true)
      case .loadingEnded: next.loadingEnded(stillLoading: false)
      case .loadingEndedStillLoading: next.loadingEnded(stillLoading: true)
      case .cleared:
        {
          next.cleared()
          return false
        }()
      }
      let nextWant = expected(history + [event])
      if repairs != nextWant.repairs { Issue.record("wrong repair decision for \(event) after \(history)") }
      walk(next, history + [event], left: left - 1, seen: &seen)
    }
  }

  @Test func `every order of async and sync stops repairs history once when loading ends`() {
    var seen = 0
    Self.walk(StoppedHistoryRepair(), [], left: 5, seen: &seen)
    #expect(seen == 19_608)
  }
}
