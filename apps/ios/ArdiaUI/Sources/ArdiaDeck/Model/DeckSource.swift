import ArdiaShell
import Observation

@MainActor
public protocol DeckSource: AnyObject, Observable {
  var snapshot: DeckSnapshot { get }
  @discardableResult func perform(_ action: DeckAction) -> Bool
  func currentID(for id: String) -> String
  func recentlyClosed(limit: Int) -> [DeckTab]
  @discardableResult func reopenClosed(ids: [String], selecting: String?) -> Bool
  func duplicateTabIDs() -> [String]
  func closeDuplicates() -> [String]
  func sortPlan(_ tabIDs: [String], by key: TabSortKey) -> TabSortPlan?
  func sortUndo(_ plan: TabSortPlan) -> [String]?
}

extension DeckSource {
  public func recentlyClosed(limit: Int) -> [DeckTab] { [] }
  @discardableResult public func reopenClosed(ids: [String], selecting: String?) -> Bool { false }
  public func duplicateTabIDs() -> [String] { [] }
  public func closeDuplicates() -> [String] { [] }
  public func sortPlan(_ tabIDs: [String], by key: TabSortKey) -> TabSortPlan? { nil }
  public func sortUndo(_ plan: TabSortPlan) -> [String]? { nil }
}
