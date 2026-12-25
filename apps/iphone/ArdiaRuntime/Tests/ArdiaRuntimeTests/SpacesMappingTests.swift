import ArdiaCoreKit
import ArdiaLibrary
import Testing
@testable import ArdiaRuntime

@Suite struct SpacesMappingTests {
  private func tab(_ key: String) -> ViewPinnedTab {
    ViewPinnedTab(key: key, title: key, url: "https://\(key).example/", icon: nil)
  }

  private func bookmark(_ key: String, children: [ViewBookmark]? = nil) -> ViewBookmark {
    ViewBookmark(key: key, title: key, url: children == nil ? "https://\(key).example/" : nil, added: 0, root: .bar, children: children)
  }

  private func profile(_ id: String, icon: String? = nil, pinned: ViewPinned = ViewPinned(tiles: [], sections: []), bookmarks: [ViewBookmark] = [], isDefault: Bool = false) -> ViewProfile {
    ViewProfile(
      syncId: id, name: id, color: nil, icon: icon, isDefault: isDefault, theme: nil, sendTargets: [],
      deviceTabs: [ViewDeviceTabs(deviceId: "mac", deviceName: "Mac", kind: .mac, tabs: [ViewTab(url: "https://open.example/", title: "Open")], lastSeen: 1_700_000_000_000)],
      pinned: pinned, bookmarks: bookmarks, history: [], loginsOwner: id)
  }

  @Test("Every Space shows its tiles, pinned groups and bookmark folders from the Mac")
  func everySpaceShowsItsOwnTree() {
    let home = profile(
      "home",
      pinned: ViewPinned(
        tiles: [ViewPinnedTile(tab: tab("tile"), folder: nil), ViewPinnedTile(tab: tab("box"), folder: [tab("inbox")])],
        sections: [
          .tab(tab("loose")),
          .group(ViewPinnedGroup(key: "g", name: "Projects", icon: nil, color: nil, items: [
            .tab(tab("deep")),
            .group(ViewPinnedGroup(key: "g2", name: "Old", icon: nil, color: nil, items: [.tab(tab("deeper"))])),
          ])),
        ]),
      bookmarks: [bookmark("bar"), bookmark("folder", children: [bookmark("inner"), bookmark("sub", children: [bookmark("leaf")])])],
      isDefault: true)
    let work = profile("work", pinned: ViewPinned(tiles: [], sections: []), bookmarks: [bookmark("work")], isDefault: false)
    let view = SyncView(devices: [], profiles: [home, work], logins: [], loginsTruncated: false, search: nil, look: nil)

    let state = ViewMapping.spaces(view: view, health: .ok(syncedAtMs: nil), currentSpace: nil)
    #expect(state.currentId == "home")
    #expect(state.pages.map { $0.id } == ["home", "work"])
    let page = state.pages[0]
    #expect(page.pinned.map { $0.url } == ["https://tile.example/"])
    #expect(page.folders.map { $0.links.map { $0.url } } == [["https://inbox.example/"]])
    #expect(page.devices.first?.links.map { $0.url } == ["https://open.example/"])

    let pinned = page.pinnedRows(open: ["pinned/group-g", "pinned/group-g/group-g2"])
    #expect(pinned.map { $0.node.title } == ["tile", "loose", "Projects", "deep", "Old", "deeper"])
    #expect(pinned.map { $0.depth } == [0, 0, 0, 1, 1, 2])
    #expect(pinned.last?.node.link?.url == "https://deeper.example/")

    let bookmarks = page.bookmarkRows(open: ["bookmarks/folder", "bookmarks/folder/sub"])
    #expect(bookmarks.map { $0.node.title } == ["bar", "folder", "inner", "sub", "leaf"])
    #expect(bookmarks.map { $0.depth } == [0, 0, 1, 1, 2])
    #expect(page.bookmarkRows(open: []).map { $0.node.title } == ["bar", "folder"])

    #expect(state.pages[1].bookmarks.map { $0.title } == ["work"])
    #expect(state.pages[1].pinnedTabs.isEmpty)
  }

  @Test("Spaces stay hidden until sync is on")
  func syncOffShowsNoSpaces() {
    #expect(ViewMapping.spaces(view: nil, health: .off, currentSpace: nil) == SpacesState(sync: .off))
  }

  @Test("Synced spaces carry emoji and symbol icons from the shared core rule")
  func syncedSpacesCarrySharedIconFaces() {
    let cases: [(id: String, raw: String?, symbol: String?, emoji: String?)] = [
      ("rocket", "🚀", nil, "🚀"),
      ("dev", "👨‍💻", nil, "👨‍💻"),
      ("family3", "👨‍👩‍👧", nil, "👨‍👩‍👧"),
      ("family4", "👨‍👩‍👧‍👦", nil, "👨‍👩‍👧‍👦"),
      ("kiss4", "👩🏽‍❤️‍💋‍👨🏽", nil, "👩🏽‍❤️‍💋‍👨🏽"),
      ("blackflag", "🏴", nil, "🏴"),
      ("england", "🏴󠁧󠁢󠁥󠁮󠁧󠁿", nil, "🏴󠁧󠁢󠁥󠁮󠁧󠁿"),
      ("heart", "❤", nil, "❤\u{fe0f}"),
      ("prefixed", "symbol:briefcase.fill", "briefcase.fill", nil),
      ("plain", "laptopcomputer", "laptopcomputer", nil),
      ("default-icon", "symbol:square.stack.fill", nil, nil),
      ("accented", "é", nil, nil),
      ("two-emoji", "🚀🚀", nil, nil),
      ("five-part", "👨‍👩‍👧‍👦\u{200d}🚀", nil, nil),
      ("five-rockets", "🚀\u{200d}🚀\u{200d}🚀\u{200d}🚀\u{200d}🚀", nil, nil),
      ("bad-tag-colon", "🏴\u{e003a}\u{e007f}", nil, nil),
      ("bad-tag-upper", "🏴\u{e0041}\u{e007f}", nil, nil),
      ("bad-tag-grave", "🏴\u{e0060}\u{e007f}", nil, nil),
      ("none", nil, nil, nil),
    ]
    for item in cases {
      let parsed = LiveDeckSource.parsedIcon(item.raw)
      #expect(parsed.symbol == item.symbol, "parsedIcon symbol for \(item.id)")
      #expect(parsed.emoji == item.emoji, "parsedIcon emoji for \(item.id)")
    }

    let profiles = cases.enumerated().map { index, item in
      profile(item.id, icon: item.raw, isDefault: index == 0)
    }
    let view = SyncView(devices: [], profiles: profiles, logins: [], loginsTruncated: false, search: nil, look: nil)
    let state = ViewMapping.spaces(view: view, health: .ok(syncedAtMs: nil), currentSpace: nil)

    #expect(state.pages.count == cases.count)
    for (page, item) in zip(state.pages, cases) {
      #expect(page.id == item.id)
      #expect(page.symbol == item.symbol, "SpacePage symbol for \(item.id)")
      #expect(page.emoji == item.emoji, "SpacePage emoji for \(item.id)")
    }
  }
}
