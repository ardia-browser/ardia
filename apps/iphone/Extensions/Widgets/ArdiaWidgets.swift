import ArdiaDesign
import SwiftUI
import WidgetKit

@main
struct ArdiaWidgets: WidgetBundle {
  var body: some Widget {
    SearchWidget()
  }
}

struct SearchEntry: TimelineEntry {
  let date: Date
}

struct SearchProvider: TimelineProvider {
  func placeholder(in context: Context) -> SearchEntry { SearchEntry(date: .now) }

  func getSnapshot(in context: Context, completion: @escaping (SearchEntry) -> Void) {
    completion(SearchEntry(date: .now))
  }

  func getTimeline(in context: Context, completion: @escaping (Timeline<SearchEntry>) -> Void) {
    completion(Timeline(entries: [SearchEntry(date: .now)], policy: .never))
  }
}

struct SearchWidget: Widget {
  var body: some WidgetConfiguration {
    StaticConfiguration(kind: "com.ardia.browser.ios.search", provider: SearchProvider()) { _ in
      Label("Search", systemImage: "magnifyingglass")
        .font(.headline)
        .containerBackground(.fill.tertiary, for: .widget)
        .widgetURL(URL(string: "ardia://search"))
    }
    .configurationDisplayName("Search")
    .description("Start a search in Ardia.")
    .supportedFamilies([.systemSmall])
  }
}
