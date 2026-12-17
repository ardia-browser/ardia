import Foundation

public nonisolated enum OutboxFailure: Error, Hashable, Sendable {
  case unavailable
  case refused
  case full
}

public nonisolated protocol OutboxWriter: Sendable {
  func enqueue(_ request: OutboxRequest) throws(OutboxFailure)
  func enqueueAll(_ requests: [OutboxRequest]) throws(OutboxFailure)
}

nonisolated extension OutboxWriter {
  public func enqueueAll(_ requests: [OutboxRequest]) throws(OutboxFailure) {
    for request in requests { try enqueue(request) }
  }
}
