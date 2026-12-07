import Foundation
import Testing
import UniformTypeIdentifiers

@testable import ArdiaDesign

struct ShareInputTests {
  private func provider(url: String) -> NSItemProvider {
    NSItemProvider(object: URL(string: url)! as NSURL)
  }

  private func provider(text: String) -> NSItemProvider {
    NSItemProvider(object: text as NSString)
  }

  private func provider(page url: String, title: String) -> NSItemProvider {
    let results: NSDictionary = [ShareInput.preprocessingKey: ["url": url, "title": title]]
    return NSItemProvider(item: results, typeIdentifier: UTType.propertyList.identifier)
  }

  @Test func `Safari's page and URL become one page with its title`() async {
    let request = ShareInput.Request(
      providers: [provider(url: "https://en.wikipedia.org/wiki/Lisbon"), provider(page: "https://en.wikipedia.org/wiki/Lisbon", title: "Lisbon - Wikipedia")],
      contextTitle: ""
    )
    let item = await ShareInput.read(request)
    #expect(item == SharedItem(content: .page(URL(string: "https://en.wikipedia.org/wiki/Lisbon")!), title: "Lisbon - Wikipedia"))
    #expect(item.host == "en.wikipedia.org")
  }

  @Test func `a link inside shared text is found, and the rest of the text is the title`() async {
    let item = await ShareInput.read(.init(providers: [provider(text: "Read this https://swift.org/blog/")], contextTitle: ""))
    #expect(item.url == URL(string: "https://swift.org/blog/"))
    #expect(item.title == "Read this")
  }

  @Test func `several links ask which one, capped at ten`() async {
    let text = (1...14).map { "https://example.com/\($0)" }.joined(separator: " ")
    let item = await ShareInput.read(.init(providers: [provider(text: text)], contextTitle: ""))
    guard case .links(let urls) = item.content else { Issue.record("expected links"); return }
    #expect(urls.count == ShareInput.linkLimit)
    #expect(item.choosing(urls[2]).url == URL(string: "https://example.com/3"))
  }

  @Test(arguments: ["javascript:alert(document.cookie)", "file:///etc/passwd", "data:text/html,hi"])
  func `script, file and data links are refused by name`(text: String) async {
    let fromURL = await ShareInput.read(.init(providers: [provider(url: text)], contextTitle: ""))
    let fromText = await ShareInput.read(.init(providers: [provider(text: text)], contextTitle: ""))
    let scheme = String(text.prefix { $0 != ":" })
    #expect(fromURL.content == .refused(scheme))
    #expect(fromText.content == .refused(scheme))
  }

  @Test func `an image or nothing at all is unsupported`() async {
    let image = NSItemProvider(item: Data([0x89, 0x50]) as NSData, typeIdentifier: UTType.png.identifier)
    #expect(await ShareInput.read(.init(providers: [image], contextTitle: "")).content == .nothing)
    #expect(await ShareInput.read(.init(providers: [], contextTitle: "")).content == .nothing)
  }

  @Test func `credentials are stripped and long titles are capped`() async {
    let long = String(repeating: "a", count: 2000)
    let item = await ShareInput.read(.init(providers: [provider(page: "https://user:secret@example.com/a", title: long)], contextTitle: ""))
    #expect(item.url == URL(string: "https://example.com/a"))
    #expect(item.title.count == SharedLink.titleLimit)
  }

  @Test func `a provider that never answers can't hold the sheet past the deadline`() async {
    let stuck = NSItemProvider()
    stuck.registerItem(forTypeIdentifier: UTType.url.identifier) { _, _, _ in }
    let clock = ContinuousClock()
    let started = clock.now
    let item = await ShareInput.read(.init(providers: [stuck, provider(url: "https://swift.org/")], contextTitle: ""), deadline: .milliseconds(200))
    #expect(clock.now - started < .seconds(2))
    #expect(item.url == URL(string: "https://swift.org/"))
  }

  @Test func `oversized text is ignored`() {
    #expect(ShareInput.text(from: String(repeating: "a", count: ShareInput.rawTextLimit + 1)) == nil)
    #expect(ShareInput.text(from: String(repeating: "a", count: ShareInput.textLimit * 2)) == .text(String(repeating: "a", count: ShareInput.textLimit)))
    #expect(ShareInput.text(from: "hi") == .text("hi"))
  }
}

struct ShareTargetsTests {
  private let now = Date(timeIntervalSince1970: 1_800_000_000)

  private var snapshot: SystemSnapshot {
    SystemSnapshot(
      isSyncEnabled: true,
      spaces: [
        SystemSpace(id: "personal", name: "Personal", receivers: ["mac-1"]),
        SystemSpace(id: "work", name: "Work", isSelected: true, receivers: ["mac-1", "mac-2"]),
        SystemSpace(id: "trip", name: "Lisbon Trip", receivers: ["mac-1"]),
      ],
      macs: [SystemMac(id: "mac-1", name: "MacBook Pro", lastSeen: now), SystemMac(id: "mac-2", name: "Studio", lastSeen: now.addingTimeInterval(-3 * 86400))]
    )
  }

  @Test func `Spaces list the most recent first, then the selected one, then the Mac's order`() {
    let mac = snapshot.macs![0]
    #expect(ShareTargets.spaces(for: mac, in: snapshot, recents: ShareRecents()).map(\.id) == ["work", "personal", "trip"])
    let recents = ShareRecents().noting(spaceId: "trip", macId: "mac-1", key: "k", at: now)
    #expect(ShareTargets.spaces(for: mac, in: snapshot, recents: recents).map(\.id) == ["trip", "work", "personal"])
    #expect(ShareTargets.spaces(for: snapshot.macs![1], in: snapshot, recents: recents).map(\.id) == ["work"])
  }

  @Test func `the last Mac used is picked again, and a Mac with no Spaces isn't offered`() {
    var withLonely = snapshot
    withLonely.macs?.append(SystemMac(id: "mac-3", name: "Old iMac"))
    let macs = ShareTargets.macs(in: withLonely)
    #expect(macs.map(\.id) == ["mac-1", "mac-2"])
    #expect(ShareTargets.preferredMac(in: macs, recents: ShareRecents(macId: "mac-2"))?.id == "mac-2")
    #expect(ShareTargets.preferredMac(in: macs, recents: ShareRecents(macId: "gone"))?.id == "mac-1")
    #expect(ShareTargets.macs(in: SystemSnapshot(isSyncEnabled: false, spaces: withLonely.spaces, macs: withLonely.macs)).isEmpty)
  }

  @Test func `an older snapshot without Spaces still offers its Macs`() {
    let old = SystemSnapshot(isSyncEnabled: true, sendTargets: [SystemDevice(id: "mac-1", name: "MacBook Pro", kind: .mac)])
    #expect(ShareTargets.macs(in: old).map(\.id) == ["mac-1"])
  }

  @Test func `search matches names without case or accents, and a Mac unseen for a day is offline`() {
    let spaces = snapshot.spaces!
    #expect(ShareTargets.filter(spaces, query: " lisbon ").map(\.id) == ["trip"])
    #expect(ShareTargets.filter(spaces, query: "").count == 3)
    #expect(!ShareTargets.isOffline(snapshot.macs![0], now: now))
    #expect(ShareTargets.isOffline(snapshot.macs![1], now: now))
  }
}

struct ShareTitleTests {
  @Test func `a long Mac name keeps its start and end in the title`() {
    #expect(ShareTargets.titleName("MacBook Pro") == "MacBook Pro")
    let long = "Studio Office Very Long MacBook Pro 16 inch"
    let short = ShareTargets.titleName(long)
    #expect(short.count == ShareTargets.titleNameLimit)
    #expect(short == "Studio Offic\u{2026}Pro 16 inch")
  }

  @Test func `a Space without an icon shows its initial`() {
    #expect(ShareTargets.initial(of: " personal") == "P")
    #expect(ShareTargets.initial(of: "  ") == nil)
  }
}

struct ShareRecentsTests {
  @Test func `the same page to the same Space within ten seconds is one send`() {
    let at = Date(timeIntervalSince1970: 1_800_000_000)
    let key = ShareRecents.key(url: URL(string: "https://swift.org/")!, macId: "mac-1", spaceId: "work")
    let recents = ShareRecents().noting(spaceId: "work", macId: "mac-1", key: key, at: at)
    #expect(recents.isRepeat(key, now: at.addingTimeInterval(9)))
    #expect(!recents.isRepeat(key, now: at.addingTimeInterval(11)))
    #expect(!recents.isRepeat(ShareRecents.key(url: URL(string: "https://swift.org/")!, macId: "mac-1", spaceId: "home"), now: at))
  }

  @Test func `recents keep one entry per Space and stay bounded`() {
    var recents = ShareRecents()
    for index in 0..<50 { recents = recents.noting(spaceId: "s\(index % 40)", macId: "mac-1", key: "k", at: .now) }
    #expect(recents.uses.count == ShareRecents.limit)
    #expect(Set(recents.uses.map(\.spaceId)).count == recents.uses.count)
  }

  @Test func `recents round trip through the app group and ignore a hostile file`() throws {
    let directory = FileManager.default.temporaryDirectory.appending(path: UUID().uuidString)
    defer { try? FileManager.default.removeItem(at: directory) }
    let store = SystemStore(directory: directory)
    let recents = ShareRecents().noting(spaceId: "work", macId: "mac-1", key: "k", at: Date(timeIntervalSince1970: 1_800_000_000))
    #expect(store.save(recents))
    #expect(store.loadShareRecents() == recents)
    try Data(count: ShareRecents.fileSizeLimit + 1).write(to: store.shareRecentsURL)
    #expect(store.loadShareRecents() == ShareRecents())
  }
}

struct RecentOpensTests {
  @Test func `a page opened by link and again from the inbox opens once`() {
    var opens = RecentOpens()
    let at = Date(timeIntervalSince1970: 1_800_000_000)
    let first = opens.admit("https://swift.org/", now: at)
    let repeated = opens.admit("https://swift.org/", now: at.addingTimeInterval(2))
    let other = opens.admit("https://example.com/", now: at.addingTimeInterval(2))
    let later = opens.admit("https://swift.org/", now: at.addingTimeInterval(11))
    #expect(first && !repeated && other && later)
  }
}

struct InboxAddTests {
  @Test func `a page added to an iPhone Space is kept with its Space, and a hostile Space id is refused`() {
    let directory = FileManager.default.temporaryDirectory.appending(path: UUID().uuidString)
    defer { try? FileManager.default.removeItem(at: directory) }
    let store = SystemStore(directory: directory)
    let added = SystemInboxItem(action: .add, url: "https://swift.org/", title: "Swift", spaceId: "work")
    #expect(store.enqueue(added))
    #expect(store.pendingInbox() == [added])
    #expect(!store.hasPendingSends)
    #expect(!store.enqueue(SystemInboxItem(action: .add, url: "https://swift.org/", title: "", spaceId: "../x")))
    #expect(!store.enqueue(SystemInboxItem(action: .add, url: "javascript:alert(1)", title: "")))
  }
}
