import Foundation

public nonisolated enum ShareNote: Hashable, Sendable {
  case notPaired
  case macOffline
  case noNetwork
  case refused
  case unsupported
  case couldNotSave
  case tooManyWaiting

  public init(_ status: ShareSheetModel.Status) {
    switch status {
    case .notPaired: self = .notPaired
    case .macOffline: self = .macOffline
    case .noNetwork: self = .noNetwork
    }
  }

  public init(failure: OutboxFailure?) {
    self = failure == .full ? .tooManyWaiting : .couldNotSave
  }

  public var title: LocalizedStringResource {
    switch self {
    case .notPaired: "No Mac Paired"
    case .macOffline: "Mac Offline"
    case .noNetwork: "No Network"
    case .refused: "Can’t Share This Link"
    case .unsupported: "No Web Page"
    case .couldNotSave: "Couldn’t Save"
    case .tooManyWaiting: "Too Many Waiting"
    }
  }

  public var detail: LocalizedStringResource {
    switch self {
    case .notPaired: "Pair a Mac to send pages to it."
    case .macOffline: "Sends when your Mac is back online."
    case .noNetwork: "Sends when you’re back online."
    case .refused: "Ardia shares web pages only."
    case .unsupported: "Share a web page or a link."
    case .couldNotSave: "Couldn’t save the page. Open Ardia and try again."
    case .tooManyWaiting: "Too many pages are waiting. Open Ardia and try again."
    }
  }

  public var symbol: String {
    switch self {
    case .notPaired: "laptopcomputer.slash"
    case .macOffline: "moon.zzz"
    case .noNetwork: "wifi.slash"
    case .refused: "hand.raised"
    case .unsupported: "questionmark.circle"
    case .couldNotSave: "exclamationmark.triangle"
    case .tooManyWaiting: "tray.full"
    }
  }
}
