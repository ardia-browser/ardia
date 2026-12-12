#if os(iOS)
import ArdiaDesign
import ArdiaShell
import SwiftUI

struct BookmarksList: View {
  let parent: String?
  let title: String?

  @Environment(AppModel.self) private var app
  @Environment(LibraryStore.self) private var store
  @State private var nodes: [BookmarkNode]?
  @State private var query = ""
  @State private var syncOn = true

  var body: some View {
    Group {
      if let nodes {
        if nodes.isEmpty {
          if !query.isEmpty {
            ContentUnavailableView("No Results", systemImage: "magnifyingglass", description: Text("Check the spelling or try a new search for “\(query)”."))
          } else if parent != nil {
            ContentUnavailableView("Empty Folder", systemImage: "folder")
          } else {
            ContentUnavailableView(
              "No Bookmarks",
              systemImage: "book",
              description: Text(syncOn ? "Bookmarks you save on your Mac show up here." : "Sync with your Mac to see its bookmarks here.")
            )
          }
        } else {
          List {
            let folders = nodes.filter(\.isFolder)
            let links = nodes.filter { !$0.isFolder }
            if !folders.isEmpty {
              Section {
                ForEach(folders) { folder in
                  NavigationLink(value: folder) {
                    HStack {
                      Label(folder.displayTitle, systemImage: "folder")
                      Spacer()
                      Text(folder.childCount, format: .number)
                        .foregroundStyle(.secondary)
                    }
                    .padding(.vertical, 10)
                  }
                  .modifier(LibraryRowStyle())
                }
              }
            }
            Section {
              ForEach(links) { bookmark in
                BookmarkRow(bookmark: bookmark) { if let url = bookmark.url { store.open(url, app: app) } }
                  .modifier(LibraryRowStyle())
              }
            }
          }
          .modifier(LibraryListStyle())
        }
      } else {
        ProgressView("Loading…")
      }
    }
    .navigationTitle(title ?? LibrarySection.bookmarks.title)
    .searchable(text: $query, placement: .navigationBarDrawer(displayMode: .always), prompt: "Search Bookmarks")
    .task(id: query) {
      if case .off = await store.source.spaces().sync { syncOn = false }
      let source = store.source
      let result: [BookmarkNode]
      if query.isEmpty {
        result = (try? await source.bookmarks(parent: parent)) ?? []
      } else {
        do { try await Task.sleep(for: .milliseconds(120)) } catch { return }
        result = (try? await source.searchBookmarks(query: query)) ?? []
      }
      guard !Task.isCancelled else { return }
      nodes = result
    }
  }
}

struct BookmarkRow: View {
  let bookmark: BookmarkNode
  let onOpen: () -> Void

  @Environment(AppModel.self) private var app

  var body: some View {
    Button(action: onOpen) {
      LinkRow(title: bookmark.displayTitle, url: bookmark.url) {
        Text(bookmark.host)
      }
      .padding(.vertical, 6)
    }
    .buttonStyle(.plain)
    .accessibilityHint("Opens the page.")
    .contextMenu {
      if let link = bookmark.url {
        Button("Copy Link", systemImage: "link") { LibraryPasteboard.copy(link, app: app) }
        if let url = URL(string: link) {
          ShareLink(item: url) { Label("Share", systemImage: "square.and.arrow.up") }
        }
      }
    }
  }
}
#endif
