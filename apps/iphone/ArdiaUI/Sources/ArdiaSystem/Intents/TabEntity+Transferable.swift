import CoreTransferable
import Foundation

extension TabEntity {
  @TransferRepresentationBuilder<TabEntity>
  public static var transferRepresentation: some TransferRepresentation {
    ProxyRepresentation { (tab: TabEntity) throws(TabExportFailure) -> URL in try tab.sharedURL() }
      .exportingCondition(\.isShareable)
    ProxyRepresentation { (tab: TabEntity) throws(TabExportFailure) -> String in try tab.sharedText() }
      .exportingCondition(\.isShareable)
  }

  nonisolated var isShareable: Bool { !isPrivate && (try? sharedURL()) != nil }

  nonisolated func sharedURL() throws(TabExportFailure) -> URL {
    guard !isPrivate, let url, let clean = WebLink.clean(url.absoluteString), let shared = URL(string: clean) else { throw .notWebPage }
    return shared
  }

  nonisolated func sharedText() throws(TabExportFailure) -> String {
    let link = try sharedURL().absoluteString
    let title = LinkRules.title(name)
    return title.isEmpty || title == link ? link : "\(title)\n\(link)"
  }
}

public nonisolated enum TabExportFailure: Error, Hashable {
  case notWebPage
}
