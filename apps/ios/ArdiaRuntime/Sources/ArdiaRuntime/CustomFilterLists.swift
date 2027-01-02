import ArdiaCoreKit
import ArdiaSettings
import ArdiaShell
import Foundation
import Observation

nonisolated struct CustomListEntry: Codable, Hashable, Sendable {
  var id: String
  var url: URL
  var title: String
}

nonisolated enum FilterListDownload {
  static let timeout: TimeInterval = 60

  @concurrent
  static func fetch(_ url: URL) async throws -> Data {
    guard url.scheme?.lowercased() == "https" else { throw FilterListRefusal.invalidAddress }
    let configuration = URLSessionConfiguration.ephemeral
    configuration.timeoutIntervalForRequest = timeout
    configuration.timeoutIntervalForResource = timeout * 2
    configuration.httpShouldSetCookies = false
    configuration.httpCookieAcceptPolicy = .never
    configuration.urlCache = nil
    configuration.requestCachePolicy = .reloadIgnoringLocalCacheData
    let session = URLSession(configuration: configuration, delegate: HTTPSOnlyRedirects(), delegateQueue: nil)
    defer { session.finishTasksAndInvalidate() }
    var request = URLRequest(url: url)
    request.httpShouldHandleCookies = false
    let (bytes, response) = try await session.bytes(for: request)
    guard let http = response as? HTTPURLResponse, (200..<300).contains(http.statusCode), http.url?.scheme?.lowercased() == "https" else {
      throw FilterListRefusal.unreachable
    }
    if http.expectedContentLength > Int64(CustomFilterList.largestText) { throw FilterListRefusal.tooLarge }
    var data = Data()
    data.reserveCapacity(Int(min(max(http.expectedContentLength, 0), 1 << 20)))
    for try await byte in bytes {
      data.append(byte)
      if data.count > CustomFilterList.largestText { throw FilterListRefusal.tooLarge }
    }
    return data
  }
}

nonisolated final class HTTPSOnlyRedirects: NSObject, URLSessionTaskDelegate {
  func urlSession(
    _ session: URLSession, task: URLSessionTask, willPerformHTTPRedirection response: HTTPURLResponse, newRequest request: URLRequest,
    completionHandler: @escaping @Sendable (URLRequest?) -> Void
  ) {
    completionHandler(request.url?.scheme?.lowercased() == "https" ? request : nil)
  }
}

@Observable
public final class CustomFilterLists {
  static let defaultsKey = "filters.custom"

  nonisolated private struct StoredEntry {
    nonisolated private struct Identity: Decodable {
      var id: String
    }

    let text: String
    let id: String?
    let list: CustomListEntry?

    init(text: String) {
      let data = Data(text.utf8)
      self.text = text
      id = (try? JSONDecoder().decode(Identity.self, from: data).id).flatMap { CustomFilterList.isCustom($0) && !$0.contains("/") ? $0 : nil }
      list = (try? JSONDecoder().decode(CustomListEntry.self, from: data)).flatMap { entry in
        guard case .success(let url) = CustomFilterList.address(entry.url.absoluteString), CustomFilterList.id(for: url) == entry.id else { return nil }
        return entry
      }
    }
  }

  private(set) var entries: [CustomListEntry] = []
  private(set) var ruleTexts: [String: String] = [:]
  private(set) var updated: [String: Date] = [:]
  private(set) var failures: [String: FilterListRefusal] = [:]
  private(set) var downloading: Set<String> = []

  @ObservationIgnored private var storedEntries: [StoredEntry] = []
  @ObservationIgnored private var adding = 0
  @ObservationIgnored private let files: FilterListFiles
  @ObservationIgnored private let legacyDirectory: URL?
  @ObservationIgnored private let defaults: UserDefaults
  @ObservationIgnored private let download: @Sendable (URL) async throws -> Data
  @ObservationIgnored private var loadTask: Task<Void, Never>?
  @ObservationIgnored private(set) var lastRemoval: Task<Void, Never>?

  convenience init(
    directory: URL?,
    legacyDirectory: URL? = nil,
    defaults: UserDefaults = UserDefaults(suiteName: SiteStore.suiteName) ?? .standard,
    download: @escaping @Sendable (URL) async throws -> Data = { try await FilterListDownload.fetch($0) }
  ) {
    self.init(files: FilterListFiles(directory: directory), legacyDirectory: legacyDirectory, defaults: defaults, download: download)
  }

  init(
    files: FilterListFiles,
    legacyDirectory: URL?,
    defaults: UserDefaults,
    download: @escaping @Sendable (URL) async throws -> Data
  ) {
    self.files = files
    self.legacyDirectory = legacyDirectory
    self.defaults = defaults
    self.download = download
    guard let data = defaults.data(forKey: Self.defaultsKey) else { return }
    var seen: Set<String> = []
    storedEntries = storedListEntries(text: String(decoding: data, as: UTF8.self)).map { StoredEntry(text: $0) }.filter { entry in
      entry.list.map { seen.insert($0.id).inserted } ?? true
    }
    entries = Self.shown(storedEntries)
  }

  public static func standard() -> CustomFilterLists {
    let support = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask).first
    let caches = FileManager.default.urls(for: .cachesDirectory, in: .userDomainMask).first
    return CustomFilterLists(
      directory: support?.appending(path: "FilterLists", directoryHint: .isDirectory),
      legacyDirectory: caches?.appending(path: "Blocking/Filters/Lists", directoryHint: .isDirectory)
    )
  }

  var ids: [String] { entries.map(\.id) }

  func load() async {
    if let loadTask {
      await loadTask.value
      return
    }
    let task = Task { @MainActor in
      let ids = self.ids.filter { self.ruleTexts[$0] == nil }
      let read = await Self.read(ids, directory: self.files.directory, legacy: self.legacyDirectory)
      for (id, file) in read where self.entries.contains(where: { $0.id == id }) {
        if self.ruleTexts[id] == nil {
          self.ruleTexts[id] = file.text
          self.updated[id] = file.modified
        }
      }
    }
    loadTask = task
    await task.value
  }

  func add(_ address: String, known: Set<String>) async -> Result<String, FilterListRefusal> {
    let url: URL
    switch CustomFilterList.address(address) {
    case .success(let valid): url = valid
    case .failure(let refusal): return .failure(refusal)
    }
    let id = CustomFilterList.id(for: url)
    guard !known.contains(id), !entries.contains(where: { $0.id == id || $0.url == url }), !downloading.contains(id) else { return .failure(.alreadyAdded) }
    guard entries.count + adding < CustomFilterList.mostLists else { return .failure(.tooMany) }
    adding += 1
    downloading.insert(id)
    defer {
      adding -= 1
      downloading.remove(id)
    }
    let text: String
    do {
      text = try await fetchText(url)
    } catch {
      return .failure(CustomFilterList.refusal(for: error))
    }
    guard !entries.contains(where: { $0.id == id }) else { return .failure(.alreadyAdded) }
    let entry = CustomListEntry(id: id, url: url, title: CustomFilterList.title(in: text, fallback: url))
    guard let data = try? JSONEncoder().encode(entry), await files.change(.write(text), at: files.take(id)) else { return .failure(.couldNotSave) }
    ruleTexts[id] = text
    updated[id] = .now
    failures[id] = nil
    save(storedEntries.filter { $0.id != id } + [StoredEntry(text: String(decoding: data, as: UTF8.self))])
    return .success(id)
  }

  func remove(_ id: String) {
    guard entries.contains(where: { $0.id == id }) else { return }
    save(storedEntries.filter { $0.id != id })
    loadTask = nil
    ruleTexts[id] = nil
    updated[id] = nil
    failures[id] = nil
    deleteFiles([id])
  }

  func removeAll() {
    guard !storedEntries.isEmpty else { return }
    let ids = storedEntries.compactMap(\.id)
    save([])
    ruleTexts = [:]
    updated = [:]
    failures = [:]
    deleteFiles(ids)
  }

  private func deleteFiles(_ ids: [String]) {
    let files = files
    let turns = ids.map { files.take($0) }
    lastRemoval = Task {
      for turn in turns { await files.change(.delete, at: turn) }
    }
  }

  func refresh() async {
    await load()
    for entry in entries where !downloading.contains(entry.id) && ids.contains(entry.id) {
      downloading.insert(entry.id)
      defer { downloading.remove(entry.id) }
      let turn = files.take(entry.id)
      do {
        let text = try await fetchText(entry.url)
        let written = await files.change(.write(text), at: turn)
        guard files.isLatest(turn) else { continue }
        if written {
          ruleTexts[entry.id] = text
          updated[entry.id] = .now
          failures[entry.id] = nil
        } else {
          failures[entry.id] = .couldNotSave
        }
      } catch {
        guard files.isLatest(turn) else { continue }
        failures[entry.id] = CustomFilterList.refusal(for: error)
      }
    }
  }

  private func fetchText(_ url: URL) async throws -> String {
    let data = try await download(url)
    guard data.count <= CustomFilterList.largestText else { throw FilterListRefusal.tooLarge }
    guard let text = CustomFilterList.text(from: data), CustomFilterList.looksLikeFilterList(text) else { throw FilterListRefusal.notAFilterList }
    return text
  }

  private func save(_ next: [StoredEntry]) {
    storedEntries = next
    entries = Self.shown(next)
    defaults.set(Data("[\(next.map(\.text).joined(separator: ","))]".utf8), forKey: Self.defaultsKey)
  }

  private static func shown(_ stored: [StoredEntry]) -> [CustomListEntry] {
    Array(stored.compactMap(\.list).prefix(CustomFilterList.mostLists))
  }

  nonisolated struct StoredText: Sendable {
    var text: String
    var modified: Date?
  }

  @concurrent
  nonisolated static func read(_ ids: [String], directory: URL?, legacy: URL?) async -> [String: StoredText] {
    var found: [String: StoredText] = [:]
    for id in ids {
      for base in [directory, legacy].compactMap(\.self) {
        let file = base.appending(path: id + ".txt")
        let attributes = try? FileManager.default.attributesOfItem(atPath: file.path(percentEncoded: false))
        guard let size = attributes?[.size] as? Int, size <= CustomFilterList.largestText,
          let data = try? Data(contentsOf: file), let text = CustomFilterList.text(from: data)
        else { continue }
        found[id] = StoredText(text: text, modified: attributes?[.modificationDate] as? Date)
        break
      }
    }
    return found
  }
}
