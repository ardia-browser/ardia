import Foundation

public enum ActionOpenFlow {
  public static func run(
    _ item: SharedItem,
    open: (URL) async -> Bool,
    outbox: any OutboxWriter,
    signal: () -> Void = OutboxSignal.post
  ) async -> OpenFallback? {
    guard let link = item.link, let request = ShareOutboxPlan.open(item) else { return .noWebPage }
    if let url = SystemLink.open(url: link.url).url(), await open(url) { return nil }
    switch await outbox.enqueueInBackground(request) {
    case nil:
      signal()
      return .opensLater
    case .full:
      return .tooManyWaiting
    case .refused, .unavailable:
      return .couldNotOpen
    }
  }
}
