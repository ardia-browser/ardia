import Foundation

enum SessionHistory {
  static func trimming(_ data: Data, removed: (Int, String) -> Bool) -> Data? {
    let state = StoppedLoad.restoration(of: data).state
    guard state.count > 4,
      var root = try? PropertyListSerialization.propertyList(from: state.dropFirst(4), format: nil) as? [String: Any],
      var history = root["SessionHistory"] as? [String: Any],
      let entries = history["SessionHistoryEntries"] as? [[String: Any]],
      let current = history["SessionHistoryCurrentIndex"] as? Int, entries.indices.contains(current) else { return nil }
    var kept = [[String: Any]]()
    for (index, entry) in entries.enumerated() {
      guard let url = entry["SessionHistoryEntryURL"] as? String else { return nil }
      if index == current {
        history["SessionHistoryCurrentIndex"] = kept.count
      } else if removed(index, url) {
        continue
      }
      kept.append(entry)
    }
    if let url = root["ProvisionalURL"] as? String, removed(-1, url) {
      root["ProvisionalURL"] = nil
    } else if kept.count == entries.count {
      return data
    }
    history["SessionHistoryEntries"] = kept
    root["SessionHistory"] = history
    guard let body = try? PropertyListSerialization.data(fromPropertyList: root, format: .binary, options: 0) else { return nil }
    return data.prefix(data.count - state.count) + state.prefix(4) + body
  }
}
