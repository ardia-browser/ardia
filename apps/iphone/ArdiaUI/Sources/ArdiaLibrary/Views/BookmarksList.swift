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
            ContentUnavailableView.search(text: query)
          } else if parent != nil {
            ContentUnavailableView("Empty Folder", systemImage: "folder")
          } else if syncOn {
            ContentUnavailableView("No Bookmarks", systemImage: "book")
              .preference(key: LibraryEmptyKey.self, value: true)
          } else {
            ContentUnavailableView {
              Label("No Bookmarks", systemImage: "book")
            } description: {
              Text("Sync with your Mac to see its bookmarks.")
            } actions: {
              Button("Set Up Sync") { app.send(.present(.settings(page: "sync"))) }
                .buttonStyle(.glassProminent)
                .controlSize(.large)
            }
            .preference(key: LibraryEmptyKey.self, value: true)
          }
        } else {
          List {
            let folders = nodes.filter(\.isFolder)
            let links = nodes.filter { !$0.isFolder }
            if !folders.isEmpty {
              Section {
                ForEach(folders) { folder in
                  NavigationLink(value: folder) {
                    LabeledContent {
                      Text(folder.childCount, format: .number)
                    } label: {
                      Label(folder.displayTitle, systemImage: "folder")
                    }
                  }
                }
              }
            }
            if !links.isEmpty {
              Section {
                ForEach(links) { bookmark in
                  BookmarkRow(bookmark: bookmark) { if let url = bookmark.url { store.open(url, app: app) } }
                }
              }
            }
          }
          .modifier(LibraryListStyle())
        }
      } else {
        Color.clear
      }
    }
    .navigationTitle(title ?? LibrarySection.bookmarks.title)
    .searchable(text: $query, placement: .navigationBarDrawer(displayMode: .always), prompt: "Search Bookmarks")
    .task {
      if case .off = await store.source.spaces().sync { syncOn = false }
    }
    .task(id: query) {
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

  var body: some View {
    Button(action: onOpen) {
      LinkRow(title: bookmark.displayTitle, url: bookmark.url) {
        Text(bookmark.host)
      }
    }
    .tint(.primary)
    .linkMenu(title: bookmark.displayTitle, url: bookmark.url ?? "", host: bookmark.host, open: onOpen)
  }
}
#endif
