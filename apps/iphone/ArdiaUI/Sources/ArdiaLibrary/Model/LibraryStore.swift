import ArdiaShell
import Foundation
import Observation

@Observable
public final class LibraryStore {
  public enum Load<Value: Sendable>: Sendable {
    case loading
    case loaded(Value)
    case failed
  }

  public let source: any LibrarySource
  public var now: () -> Date
  public var calendar: Calendar
  public var locale: Locale
  public private(set) var interval: ArchiveInterval

  public init(source: any LibrarySource, now: @escaping () -> Date = { Date() }, calendar: Calendar = .current, locale: Locale = .current) {
    self.source = source
    self.now = now
    self.calendar = calendar
    self.locale = locale
    interval = source.archiveInterval()
  }

  public func setInterval(_ interval: ArchiveInterval) {
    do {
      try source.setArchiveInterval(interval)
      self.interval = interval
    } catch {
      self.interval = source.archiveInterval()
    }
  }

  public func archive(query: String) async throws -> [DaySection<ArchivedTab>] {
    let items = try await source.archived(query: query)
    let searching = !query.trimmingCharacters(in: .whitespaces).isEmpty
    return await Self.archiveSections(items, searching: searching, now: now(), calendar: calendar, locale: locale)
  }

  public func history(query: String) async throws -> [DaySection<HistoryVisit>] {
    let items = try await source.history(query: query)
    return await Self.historySections(items, now: now(), calendar: calendar, locale: locale)
  }

  @concurrent
  nonisolated static func archiveSections(_ items: [ArchivedTab], searching: Bool, now: Date, calendar: Calendar, locale: Locale) async
    -> [DaySection<ArchivedTab>]
  {
    if searching { return items.isEmpty ? [] : [DaySection(id: "results", title: "", items: items)] }
    return DaySections.group(items, date: \.archivedAt, now: now, calendar: calendar, locale: locale, style: .archive)
  }

  @concurrent
  nonisolated static func historySections(_ items: [HistoryVisit], now: Date, calendar: Calendar, locale: Locale) async -> [DaySection<HistoryVisit>] {
    DaySections.group(items, date: \.visitedAt, now: now, calendar: calendar, locale: locale, style: .history)
  }

  public func open(_ url: String, app: AppModel) {
    guard let validated = try? app.core.validateExternalUrl(url, source: .typed) else { return }
    app.send(.dismissSheet)
    app.openPage(validated, isPrivate: app.isIncognito)
  }
}
