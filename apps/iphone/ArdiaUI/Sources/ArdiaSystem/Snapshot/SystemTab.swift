import ArdiaDesign
import Foundation

public nonisolated struct SystemTab: Codable, Hashable, Identifiable, Sendable {
  public var title: String
  public var url: String
  public var tabID: String?

  public var id: String { tabID ?? url }

  public init(title: String, url: String, tabID: String? = nil) {
    self.title = title
    self.url = url
    self.tabID = tabID
  }

  public var host: String? { WebLink.host(of: url) }

  public var displayTitle: String {
    let trimmed = title.trimmingCharacters(in: .whitespacesAndNewlines)
    return trimmed.isEmpty ? (host ?? url) : trimmed
  }

  public var subtitle: String? {
    guard let host else { return nil }
    let title = displayTitle.lowercased()
    let bare = host.hasPrefix("www.") ? String(host.dropFirst(4)) : host
    return title == host || title == bare || title == "www." + bare ? nil : host
  }

  public var siteLetter: String {
    Monogram.letter(of: host).map(String.init) ?? ""
  }

  public var nameLetter: String {
    displayTitle.first(where: { $0.isLetter || $0.isNumber }).map { String($0).uppercased() } ?? siteLetter
  }

  func sanitized() -> SystemTab? {
    guard let url = WebLink.clean(url) else { return nil }
    return SystemTab(title: LinkRules.title(title), url: url, tabID: tabID.flatMap { LinkRules.isCleanID($0) ? $0 : nil })
  }
}
