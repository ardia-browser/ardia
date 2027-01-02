import ArdiaDesign
import ArdiaWeb
import SwiftUI

#if canImport(UIKit)

nonisolated extension EnvironmentValues {
  @Entry public var readerSizeStep: Binding<Int> = .constant(ReaderPreferences.defaultStep)
  @Entry public var readerSerif: Binding<Bool> = .constant(true)
  @Entry public var readerThemeName: Binding<String> = .constant("")
}

struct ReaderView: View {
  let phase: ReaderPhase?
  let done: () -> Void

  @Environment(\.colorScheme) private var scheme
  @Environment(\.readerSizeStep) private var step
  @Environment(\.readerSerif) private var serif
  @Environment(\.readerThemeName) private var themeName

  private var preferences: ReaderPreferences {
    ReaderPreferences(step: step.wrappedValue, serif: serif.wrappedValue, theme: ReaderTheme(rawValue: themeName.wrappedValue))
  }

  private var theme: ReaderTheme { preferences.theme ?? (scheme == .dark ? .dark : .light) }
  private var ink: Color { ReaderInk.ink(theme) }

  var body: some View {
    ZStack(alignment: .top) {
      ReaderInk.background(theme).ignoresSafeArea()
      content
        .animation(Motion.fade, value: arrived)
      topBand
    }
    .environment(\.colorScheme, theme == .dark ? .dark : .light)
  }

  private var arrived: Bool {
    switch phase {
    case .article, .notFound: true
    case .loading, nil: false
    }
  }

  @ViewBuilder
  private var content: some View {
    switch phase {
    case .article(let article):
      ScrollView {
        ReaderArticleView(article: article, preferences: preferences, ink: ink)
          .frame(maxWidth: 680)
          .padding(.horizontal, Spacing.medium)
          .padding(.top, 62)
          .padding(.bottom, 40)
          .frame(maxWidth: .infinity)
      }
      .scrollEdgeEffectStyle(.soft, for: .top)
      .transition(.opacity)
    case .notFound:
      ContentUnavailableView(String(localized: "No Article Found"), systemImage: "doc.plaintext")
        .foregroundStyle(ink)
        .transition(.opacity)
    case .loading, nil:
      VStack(spacing: Spacing.small) {
        ProgressView()
        Text(String(localized: "Loading Article…")).foregroundStyle(ink.opacity(0.6))
      }
      .frame(maxWidth: .infinity, maxHeight: .infinity)
      .transition(.opacity)
    }
  }

  private var topBand: some View {
    GlassEffectContainer {
      HStack {
        Menu {
          Button(String(localized: "Smaller Text"), systemImage: "textformat.size.smaller") { step.wrappedValue = preferences.shrunk().step }
            .disabled(!preferences.canShrink)
          Button(String(localized: "Larger Text"), systemImage: "textformat.size.larger") { step.wrappedValue = preferences.grown().step }
            .disabled(!preferences.canGrow)
          Picker(String(localized: "Font"), selection: serif) {
            Text("New York").tag(true)
            Text("San Francisco").tag(false)
          }
          .pickerStyle(.inline)
          Picker(String(localized: "Theme"), selection: themeBinding) {
            Text(String(localized: "Light")).tag(ReaderTheme.light)
            Text(String(localized: "Sepia")).tag(ReaderTheme.sepia)
            Text(String(localized: "Dark")).tag(ReaderTheme.dark)
          }
          .pickerStyle(.inline)
        } label: {
          Image(systemName: "textformat.size")
            .font(.system(size: TextRole.body.referenceSize, weight: .medium))
            .frame(width: 30, height: 30)
        }
        .buttonStyle(.glass)
        .buttonBorderShape(.circle)
        .accessibilityLabel(String(localized: "Text Appearance"))
        Spacer()
        Button(action: done) {
          Text(String(localized: "Done")).textRole(.label).padding(.horizontal, Spacing.hairline).frame(minHeight: 30)
        }
        .buttonStyle(.glass)
        .buttonBorderShape(.capsule)
      }
      .padding(.horizontal, Spacing.page)
      .frame(minHeight: 46)
    }
  }

  private var themeBinding: Binding<ReaderTheme> {
    Binding(get: { theme }, set: { themeName.wrappedValue = $0.rawValue })
  }
}
#endif

enum ReaderInk {
  static func background(_ theme: ReaderTheme) -> Color {
    switch theme {
    case .light: ReaderPalette.lightBackground.color
    case .sepia: ReaderPalette.sepiaBackground.color
    case .dark: ReaderPalette.darkBackground.color
    }
  }

  static func ink(_ theme: ReaderTheme) -> Color {
    switch theme {
    case .light: ReaderPalette.lightInk.color
    case .sepia: ReaderPalette.sepiaInk.color
    case .dark: ReaderPalette.darkInk.color
    }
  }
}

struct ReaderArticleView: View {
  let article: ReaderArticle
  let preferences: ReaderPreferences
  let ink: Color

  @State private var images = PageImageFetcher()

  private var size: CGFloat { CGFloat(preferences.bodySize) }
  private var design: Font.Design { preferences.serif ? .serif : .default }

  private var articleTexts: [String] {
    [article.title] + article.blocks.compactMap { block in
      switch block {
      case .heading(let text, _), .paragraph(let text), .quote(let text), .listItem(let text, _): text
      case .image(_, let caption): caption.isEmpty ? nil : caption
      case .code: nil
      }
    }
  }

  var body: some View {
    InReadingDirection(articleTexts) {
      VStack(alignment: .leading, spacing: size * 0.9) {
        VStack(alignment: .leading, spacing: 10) {
          if !article.source.isEmpty {
            Text(article.source).textRole(.supporting).fontWeight(.medium).foregroundStyle(ink.opacity(0.6)).lineLimit(2)
              .writingDirection(strategy: .default).frame(maxWidth: .infinity, alignment: .leading)
          }
          InReadingDirection(article.title) {
            Text(article.title).font(.system(size: size * 1.55, weight: .bold, design: design)).lineSpacing(size * 1.55 * 0.2)
              .foregroundStyle(ink).frame(maxWidth: .infinity, alignment: .leading).accessibilityAddTraits(.isHeader)
          }
          Text(String(localized: "\(article.minutes) min read")).textRole(.supporting).foregroundStyle(ink.opacity(0.6))
            .writingDirection(strategy: .default).frame(maxWidth: .infinity, alignment: .leading)
        }
        if let lead = article.leadImage { ReaderImage(url: lead, caption: "", ink: ink, images: images) }
        ForEach(Array(article.blocks.enumerated()), id: \.offset) { _, block in
          blockView(block)
        }
      }
    }
    .textSelection(.enabled)
  }

  @ViewBuilder
  private func blockView(_ block: ReaderArticle.Block) -> some View {
    switch block {
    case .heading(let text, let level):
      InReadingDirection(text) {
        Text(text).font(.system(size: size * (level <= 2 ? 1.3 : 1.12), weight: .semibold, design: design))
          .foregroundStyle(ink).frame(maxWidth: .infinity, alignment: .leading).accessibilityAddTraits(.isHeader)
      }
    case .paragraph(let text):
      InReadingDirection(text) { styledBody(Text(text)) }
    case .quote(let text):
      InReadingDirection(text) {
        styledBody(Text(text)).italic().padding(.leading, 14).overlay(alignment: .leading) { Rectangle().fill(ink.opacity(0.25)).frame(width: 3) }
      }
    case .listItem(let text, let ordered):
      InReadingDirection(text) {
        HStack(alignment: .firstTextBaseline, spacing: Spacing.tight) {
          Text(ordered ? "–" : "•").foregroundStyle(ink.opacity(0.6))
          styledBody(Text(text))
        }.frame(maxWidth: .infinity, alignment: .leading)
      }
    case .code(let code):
      ScrollView(.horizontal) {
        Text(code).font(.system(size: size * 0.8, design: .monospaced)).foregroundStyle(ink).padding(Spacing.small)
      }
      .frame(maxWidth: .infinity, alignment: .leading)
      .background(ink.opacity(0.06), in: .rect(cornerRadius: 10))
      .environment(\.layoutDirection, .leftToRight)
      .writingDirection(strategy: .default)
    case .image(let url, let caption):
      ReaderImage(url: url, caption: caption, ink: ink, images: images)
    }
  }

  private func styledBody(_ content: Text) -> some View {
    content
      .font(.system(size: size, design: design))
      .lineSpacing(size * 0.52)
      .foregroundStyle(ink)
      .frame(maxWidth: .infinity, alignment: .leading)
  }
}

private struct ReaderImage: View {
  let url: URL
  let caption: String
  let ink: Color
  let images: PageImageFetcher

  @State private var picture: CGImage?

  var body: some View {
    VStack(alignment: .leading, spacing: 6) {
      if let picture {
        Image(decorative: picture, scale: 1).resizable().aspectRatio(contentMode: .fit).clipShape(.rect(cornerRadius: Radius.control))
      } else {
        Color.clear.frame(height: 0)
      }
      if !caption.isEmpty {
        InReadingDirection(caption) {
          Text(caption).textRole(.caption).foregroundStyle(ink.opacity(0.6)).frame(maxWidth: .infinity, alignment: .leading)
        }
      }
    }
    .accessibilityElement(children: .combine)
    .task(id: url) { picture = await images.picture(at: url, widest: 1600) }
  }
}
