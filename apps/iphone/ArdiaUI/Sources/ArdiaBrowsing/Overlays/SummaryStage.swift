#if canImport(UIKit)
import ArdiaDesign
import ArdiaWeb
import SwiftUI

struct SummaryStage: View {
  let phase: SummaryPhase
  let title: String
  let host: String
  let isPrivate: Bool
  let share: (String) -> Void
  let close: () -> Void

  @Environment(\.accessibilityReduceMotion) private var reduceMotion

  var body: some View {
    ZStack(alignment: .bottom) {
      backdrop
      ScrollView {
        content
          .frame(maxWidth: 560, alignment: .leading)
          .padding(24)
          .padding(.top, 40)
          .padding(.bottom, 100)
          .frame(maxWidth: .infinity)
      }
      .scrollEdgeEffectStyle(.soft, for: .bottom)
      footer
    }
    .environment(\.colorScheme, isPrivate ? .dark : .light)
    .accessibilityAddTraits(.isModal)
    .accessibilityAction(.escape, close)
  }

  private var backdrop: some View {
    ZStack {
      Color(uiColor: .systemBackground)
      Circle().fill(Color.accentColor.opacity(0.35)).frame(width: 240, height: 200).blur(radius: 64).scaleEffect(1.7).offset(x: -80, y: -220)
      Circle().fill(Color.purple.opacity(0.3)).frame(width: 240, height: 200).blur(radius: 64).scaleEffect(1.7).offset(x: 100, y: 240)
    }
    .ignoresSafeArea()
    .accessibilityHidden(true)
  }

  @ViewBuilder
  private var content: some View {
    switch phase {
    case .reading:
      loading
    case .writing(let text), .done(let text):
      VStack(alignment: .leading, spacing: 24) {
        Text(title).font(.footnote.weight(.semibold)).foregroundStyle(.secondary).lineLimit(2)
        Text(text)
          .font(.body)
          .foregroundStyle(.primary.opacity(0.88))
          .textSelection(.enabled)
          .contentTransition(.opacity)
          .animation(reduceMotion ? nil : .spring(duration: 0.7), value: text)
        if case .done = phase {
          Text(String(localized: "Written on this iPhone by Apple Intelligence. Nothing left the phone."))
            .font(.footnote).foregroundStyle(.secondary)
            .accessibilityAddTraits(.updatesFrequently)
        }
      }
    case .unavailable(let reason):
      ContentUnavailableView(reason.title, systemImage: "sparkle", description: Text(reason.message))
        .padding(.top, 120)
    }
  }

  private var loading: some View {
    VStack(spacing: 10) {
      Text(title).font(.system(size: 13, weight: .semibold)).lineLimit(1).multilineTextAlignment(.center)
      Text(String(localized: "Summarizing…")).font(.headline.weight(.medium)).foregroundStyle(.secondary)
    }
    .frame(maxWidth: .infinity)
    .padding(.top, 220)
  }

  private var shareableText: String? {
    if case .done(let text) = phase { text } else { nil }
  }

  private var footer: some View {
    GlassEffectContainer(spacing: 8) {
      HStack(spacing: 8) {
        Button { if let text = shareableText { share(text) } } label: {
          Image(systemName: "square.and.arrow.up").font(.system(size: 18)).frame(width: 48, height: 48)
        }
        .buttonStyle(.ardiaGlyphOnGlass)
        .glassEffect(.regular.interactive(), in: .circle)
        .opacity(shareableText == nil ? 0.3 : 1)
        .disabled(shareableText == nil)
        .accessibilityLabel(String(localized: "Share Summary"))
        Button(action: close) {
          HStack(spacing: 6) {
            Image(systemName: "sparkle").font(.system(size: 11, weight: .bold))
            Text(String(localized: "Back to \(host)")).font(.subheadline.weight(.medium)).lineLimit(1)
          }
          .padding(.horizontal, 16)
          .frame(maxWidth: .infinity, minHeight: 48)
        }
        .buttonStyle(.ardiaGlyphOnGlass)
        .glassEffect(.regular.interactive(), in: .capsule)
        Button(action: close) {
          Image(systemName: "xmark").font(.system(size: 17)).frame(width: 48, height: 48)
        }
        .buttonStyle(.ardiaGlyphOnGlass)
        .glassEffect(.regular.interactive(), in: .circle)
        .accessibilityLabel(String(localized: "Close Summary"))
      }
    }
    .padding(.horizontal, 24)
    .padding(.bottom, 21.5)
  }
}
#endif
