import Foundation

public nonisolated struct MacSpaceOption: Hashable, Sendable, Identifiable {
  public let space: SystemSpace
  public let mac: SystemMac
  public let macCount: Int

  public var id: String { space.id }
}

public nonisolated struct MacSendTarget: Hashable, Sendable {
  public let mac: SystemMac
  public let space: SystemSpace?
}

public nonisolated enum MacSpaceChoice {
  public static func options(in snapshot: SystemSnapshot, recents: ShareRecents) -> [MacSpaceOption] {
    let macs = orderedMacs(in: snapshot, recents: recents)
    var seen = Set<String>()
    return macs.flatMap { mac in
      ShareTargets.spaces(for: mac, in: snapshot, recents: recents)
        .filter { seen.insert($0.id).inserted }
        .map { MacSpaceOption(space: $0, mac: mac, macCount: macs.count) }
    }
  }

  public static func preferred(in snapshot: SystemSnapshot, recents: ShareRecents) -> MacSpaceOption? {
    options(in: snapshot, recents: recents).first
  }

  public static func known(_ ids: [String], in options: [MacSpaceOption]) -> [MacSpaceOption] {
    let wanted = Set(ids.compactMap { SystemText.identifier($0) })
    return options.filter { wanted.contains($0.id) }
  }

  public static func matching(_ text: String, in options: [MacSpaceOption]) -> [MacSpaceOption] {
    let needle = text.trimmingCharacters(in: .whitespacesAndNewlines)
    guard !needle.isEmpty else { return options }
    return options.filter { $0.space.name.localizedStandardContains(needle) }
  }

  public static func target(spaceID: String?, in snapshot: SystemSnapshot, recents: ShareRecents) -> MacSendTarget? {
    let options = options(in: snapshot, recents: recents)
    if let spaceID {
      return known([spaceID], in: options).first.map { MacSendTarget(mac: $0.mac, space: $0.space) }
    }
    if let first = options.first { return MacSendTarget(mac: first.mac, space: first.space) }
    return orderedMacs(in: snapshot, recents: recents).first.map { MacSendTarget(mac: $0, space: nil) }
  }

  public static func lastSend(in recents: ShareRecents) -> (macId: String, spaceId: String?, url: String, atMs: Int64)? {
    guard let last = recents.lastSend else { return nil }
    let parts = last.key.split(separator: "\n", maxSplits: 2, omittingEmptySubsequences: false).map(String.init)
    guard parts.count == 3, !parts[0].isEmpty, !parts[2].isEmpty else { return nil }
    return (parts[0], parts[1].isEmpty ? nil : parts[1], parts[2], last.atMs)
  }

  static func orderedMacs(in snapshot: SystemSnapshot, recents: ShareRecents) -> [SystemMac] {
    let macs = ShareTargets.macs(in: snapshot)
    guard let preferred = ShareTargets.preferredMac(in: macs, recents: recents) else { return macs }
    return [preferred] + macs.filter { $0.id != preferred.id }
  }
}
