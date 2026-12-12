#if os(iOS)
import ArdiaDesign
import ArdiaShell
import SwiftUI

struct HistoryList: View {
  @Environment(AppModel.self) private var app
  @Environment(LibraryStore.self) private var store
  @State private var visits: [HistoryVisit]?
  @State private var query = ""

  var body: some View {
    Group {
      if let visits {
        if visits.isEmpty {
          if query.isEmpty {
            ContentUnavailableView("No History", systemImage: "clock", description: Text("Pages you visit here and on your Mac show up here."))
          } else {
            ContentUnavailableView("No Results", systemImage: "magnifyingglass", description: Text("Check the spelling or try a new search for “\(query)”."))
          }
        } else {
          List {
            ForEach(store.historySections(visits)) { section in
              Section {
                ForEach(section.items) { visit in
                  HistoryRow(visit: visit, onOpen: { store.open(visit.url, app: app) }, onDelete: { delete([visit.id]) })
                    .modifier(LibraryRowStyle())
                }
                .onDelete { offsets in delete(offsets.map { section.items[$0].id }) }
              } header: {
                LibrarySectionHeader(title: section.title)
              }
            }
          }
          .modifier(LibraryListStyle())
        }
      } else {
        ProgressView("Loading…")
      }
    }
    .searchable(text: $query, placement: .navigationBarDrawer(displayMode: .always), prompt: "Search History")
    .task(id: query) {
      if !query.isEmpty {
        do { try await Task.sleep(for: .milliseconds(120)) } catch { return }
      }
      let result = (try? await store.source.history(query: query)) ?? []
      guard !Task.isCancelled else { return }
      visits = result
    }
  }

  private func delete(_ ids: [String]) {
    let source = store.source
    withAnimation { visits?.removeAll { ids.contains($0.id) } }
    Task { try? await source.deleteVisits(ids: ids) }
  }
}

struct HistoryRow: View {
  let visit: HistoryVisit
  let onOpen: () -> Void
  let onDelete: () -> Void

  @Environment(AppModel.self) private var app

  var body: some View {
    let time = visit.visitedAt.formatted(date: .omitted, time: .shortened)
    Button(action: onOpen) {
      LinkRow(title: visit.displayTitle, url: visit.url) {
        HStack(spacing: 4) {
          Image(systemName: visit.fromThisDevice ? "iphone" : "laptopcomputer")
            .font(.system(size: 13))
          Text(visit.host + " · " + time)
        }
      }
      .padding(.vertical, 6)
    }
    .buttonStyle(.plain)
    .accessibilityElement(children: .ignore)
    .accessibilityLabel("\(visit.displayTitle), \(visit.host), \(time), \(visit.fromThisDevice ? "This iPhone" : "Another device")")
    .accessibilityHint("Opens the page.")
    .accessibilityAddTraits(.isButton)
    .contextMenu {
      Button("Copy Link", systemImage: "link") { LibraryPasteboard.copy(visit.url, app: app) }
      if let url = URL(string: visit.url) {
        ShareLink(item: url) { Label("Share", systemImage: "square.and.arrow.up") }
      }
      Divider()
      Button("Delete", systemImage: "trash", role: .destructive, action: onDelete)
    }
  }
}
#endif
