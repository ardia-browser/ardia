import ArdiaDesign
import ArdiaShell
import SwiftUI
#if canImport(UIKit)
import UIKit
#endif

struct VoiceField: View {
  let voice: VoiceController
  let fontScale: CGFloat
  let retry: () -> Void

  @Environment(\.openURL) private var openURL

  private var machine: VoiceMachine { voice.machine }
  private var phase: VoicePhase { machine.phase }
  private var status: String? { VoiceCopy.status(for: phase, releaseCancels: machine.releaseCancels) }
  private var showsTranscript: Bool {
    guard !machine.releaseCancels, !machine.transcript.isEmpty else { return false }
    return phase == .listening || phase == .committing
  }

  var body: some View {
    HStack(spacing: SearchGeometry.accessorySpacing) {
      VoiceGlyph(
        symbol: VoiceCopy.symbol(for: phase, releaseCancels: machine.releaseCancels),
        level: voice.engine.level,
        listening: phase == .listening && !machine.releaseCancels,
        dimmed: phase == .arming
      )
      line
        .frame(maxWidth: .infinity, alignment: .leading)
      action
    }
    .accessibilityElement(children: .contain)
  }

  private var line: some View {
    Text(showsTranscript ? machine.transcript : (status ?? machine.transcript))
      .font(.system(size: FixedFont.searchField.scaledSize(fontScale: fontScale), weight: .medium))
      .foregroundStyle(showsTranscript ? .primary : .secondary)
      .lineLimit(1)
      .truncationMode(.head)
      .contentTransition(.opacity)
      .animation(Motion.fade, value: status)
      .accessibilityLabel(status ?? String(localized: "Voice Search"))
      .accessibilityValue(showsTranscript ? machine.transcript : "")
      .accessibilityAddTraits(.updatesFrequently)
  }

  @ViewBuilder
  private var action: some View {
    Group {
      switch phase {
      case .failed(.denied):
        Button("Settings", action: openSettings)
      case .failed(.nothingHeard), .failed(.microphone), .failed(.downloadFailed):
        Button("Try Again", action: retry)
      case .arming where machine.entry == .handsFree:
        Button("Done", action: voice.stop)
      case .listening where machine.entry == .handsFree:
        Button("Done", action: voice.stop)
      case .failed(.downloading):
        ProgressView(value: voice.downloadProgress ?? 0)
          .progressViewStyle(.circular)
          .accessibilityLabel(String(localized: "Download Progress"))
      default:
        EmptyView()
      }
    }
    .font(.system(size: 17, weight: .semibold))
    .buttonStyle(.plain)
    .foregroundStyle(.tint)
    .padding(.horizontal, 12)
    .frame(minWidth: HitTarget.minimum, minHeight: HitTarget.minimum)
    .contentShape(.rect)
    .transition(.opacity)
    .animation(Motion.fade, value: phase)
  }

  private func openSettings() {
    #if canImport(UIKit)
    if let url = URL(string: UIApplication.openSettingsURLString) { openURL(url) }
    #endif
  }
}

private struct VoiceGlyph: View {
  let symbol: String
  let level: VoiceLevel
  let listening: Bool
  let dimmed: Bool

  @State private var smoother = LevelSmoother()

  var body: some View {
    TimelineView(.animation(paused: !listening)) { context in
      Image(systemName: symbol, variableValue: listening ? smoother.next(level.current, at: context.date) : nil)
        .symbolRenderingMode(.hierarchical)
        .symbolVariableValueMode(.draw)
        .font(.system(size: SearchGeometry.accessoryGlyph, weight: .medium))
        .foregroundStyle(dimmed ? AnyShapeStyle(.tertiary) : AnyShapeStyle(.tint))
        .symbolSwap()
        .frame(width: HitTarget.minimum - SearchGeometry.accessorySpacing)
    }
    .accessibilityHidden(true)
  }
}

private final class LevelSmoother {
  private var value: Double = 0
  private var last: Date?

  func next(_ target: Float, at date: Date) -> Double {
    let step = last.map { min(max(date.timeIntervalSince($0), 0), 0.1) } ?? 0
    last = date
    let rising = Double(target) > value
    let tau = rising ? 0.05 : 0.18
    value += (Double(target) - value) * (1 - exp(-step / tau))
    return 0.15 + 0.85 * value
  }
}
