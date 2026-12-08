import Foundation

enum ResponseDownload {
  static func wanted(canShow: Bool, mainFrame: Bool, disposition: String?, response: URL?, page: URL?) -> Bool {
    if !canShow { return true }
    guard let disposition, disposition.trimmingCharacters(in: .whitespaces).lowercased().hasPrefix("attachment") else { return false }
    if mainFrame { return true }
    guard let host = PageHost.key(response) else { return false }
    return host == PageHost.key(page)
  }
}

extension ResponseDownload {
  static let longestShownName = 80

  static func shownName(suggested: String?, url: URL?) -> String {
    let named = suggested?.trimmingCharacters(in: .whitespacesAndNewlines).filter { !$0.isNewline && $0.unicodeScalars.allSatisfy { !CharacterSet.controlCharacters.contains($0) } } ?? ""
    let fromPath = url.map { $0.lastPathComponent }.flatMap { $0 == "/" ? nil : $0.removingPercentEncoding ?? $0 } ?? ""
    let name = !named.isEmpty ? named : !fromPath.isEmpty ? fromPath : (url.flatMap { PageHost.key($0) } ?? String(localized: "this file"))
    guard name.count > longestShownName else { return name }
    let ext = (name as NSString).pathExtension
    let keep = longestShownName - ext.count - 2
    return ext.isEmpty || ext.count > 8 ? String(name.prefix(longestShownName - 1)) + "…" : String(name.prefix(keep)) + "…." + ext
  }
}
