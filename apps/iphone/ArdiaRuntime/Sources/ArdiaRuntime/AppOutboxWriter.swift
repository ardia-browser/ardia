import ArdiaCoreKit
import ArdiaSystem
import Foundation

public nonisolated struct AppOutboxWriter: OutboxWriter {
  let directory: URL?

  public init(directory: URL? = AppGroup.systemDirectory) {
    self.directory = directory
  }

  public func enqueue(_ request: OutboxRequest) throws(OutboxFailure) {
    guard let directory else { throw .unavailable }
    do {
      _ = try outboxEnqueue(appGroupDir: directory.path(percentEncoded: false), action: Self.action(request), nowMs: Date().unixMilliseconds)
    } catch CoreError.OutboxFull {
      throw .full
    } catch {
      throw .refused
    }
  }

  public func enqueueAll(_ requests: [OutboxRequest]) throws(OutboxFailure) {
    guard let directory else { throw .unavailable }
    do {
      _ = try outboxEnqueueAll(appGroupDir: directory.path(percentEncoded: false), actions: requests.map(Self.action), nowMs: Date().unixMilliseconds)
    } catch CoreError.OutboxFull {
      throw .full
    } catch {
      throw .refused
    }
  }

  static func action(_ request: OutboxRequest) -> OutboxAction {
    switch request {
    case .open(let url): .open(url: url)
    case .addTab(let url, let title, let spaceId): .addTab(url: url, title: title, spaceId: spaceId)
    case .sendToMac(let url, let title, let deviceId, let spaceId): .sendToMac(url: url, title: title, deviceId: deviceId, spaceId: spaceId)
    }
  }
}
