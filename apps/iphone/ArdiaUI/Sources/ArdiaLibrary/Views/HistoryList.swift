#if os(iOS)
import ArdiaDesign
import ArdiaShell
import SwiftUI

struct HistoryList: View {
  @Environment(LibraryStore.self) private var store
  @State private var sections: [DaySection<HistoryVisit>]?
  @State private var query = ""

  var body: some View {
    Group {
      if let sections {
        if sections.isEmpty {
          if query.isEmpty {
            ContentUnavailableView("No History", systemImage: "clock", description: Text("Pages you visit here and on your Mac show up here."))
          } else {
            ContentUnavailableView.search(text: query)
          }
        } else {
          HistorySectionsList(sections: $sections)
        }
      } else {
        Color.clear
      }
    }
    .searchable(text: $query, placement: .navigationBarDrawer(displayMode: .always), prompt: "Search History")
    .task(id: query) {
      if !query.isEmpty {
        do { try await Task.sleep(for: .milliseconds(120)) } catch { return }
      }
      let result = (try? await store.history(query: query)) ?? []
      guard !Task.isCancelled else { return }
      sections = result
    }
  }
}

private struct HistorySectionsList: View {
  @Binding var sections: [DaySection<HistoryVisit>]?
  @Environment(AppModel.self) private var app
  @Environment(LibraryStore.self) private var store

  var body: some View {
    List {
      ForEach(sections ?? []) { section in
        Section(section.title) {
          ForEach(section.items) { visit in
            HistoryRow(visit: visit, onOpen: { store.open(visit.url, app: app) }, onDelete: { delete([visit.id]) })
          }
          .onDelete { offsets in delete(offsets.map { section.items[$0].id }) }
        }
      }
    }
    .modifier(LibraryListStyle())
  }

  private func delete(_ ids: [String]) {
    let source = store.source
    withAnimation { sections = sections.map { DaySections.removing(Set(ids), from: $0) } }
    Task { try? await source.deleteVisits(ids: ids) }
  }
}

struct HistoryRow: View {
  let visit: HistoryVisit
  let onOpen: () -> Void
  let onDelete: () -> Void

  @Environment(\.dynamicTypeSize) private var typeSize

  var body: some View {
    let time = visit.visitedAt.formatted(date: .omitted, time: .shortened)
    let detail = visit.host.isEmpty ? time : typeSize.isAccessibilitySize ? visit.host : "\(visit.host) · \(time)"
    Button(action: onOpen) {
      LinkRow(title: visit.displayTitle, url: visit.url) {
        HStack(spacing: Spacing.hairline) {
          Image(systemName: visit.fromThisDevice ? "iphone" : "laptopcomputer")
            .imageScale(.small)
          Text(detail)
        }
      }
    }
    .buttonStyle(.ardiaRow)
    .accessibilityElement(children: .ignore)
    .accessibilityLabel(Text("\(visit.displayTitle), \(visit.host), \(time), \(visit.fromThisDevice ? String(localized: "This iPhone") : String(localized: "Another Device"))"))
    .accessibilityAddTraits(.isButton)
    .linkMenu(title: visit.displayTitle, url: visit.url, host: visit.host, open: onOpen) {
      Divider()
      Button("Delete", systemImage: "trash", role: .destructive, action: onDelete)
    }
  }
}
#endif
