#if os(iOS)
import ArdiaDesign
import ArdiaShell
import SwiftUI

struct LibrarySwitcher: View {
  @Binding var section: LibrarySection
  let budget: CGFloat

  @Environment(\.haptics) private var haptics
  @ScaledMetric(relativeTo: .body) private var bodySize: CGFloat = LibrarySwitcherFit.nameSize
  @State private var frames: [LibrarySection: LibrarySwitcherFit.Frame] = [:]
  @State private var pressed: LibrarySection?

  private nonisolated static let space = "librarySwitcher"

  var body: some View {
    let showsName = LibrarySwitcherFit.showsName(section.title, fontScale: Double(bodySize / LibrarySwitcherFit.nameSize), segments: LibrarySwitcherFit.segmentCount, budget: Double(budget))
    HStack(spacing: 0) {
      ForEach(LibrarySection.allCases, id: \.self) { item in
        segment(item, named: showsName && item == section)
          .onGeometryChange(for: CGRect.self) { proxy in
            proxy.frame(in: .named(Self.space))
          } action: { frame in
            frames[item] = LibrarySwitcherFit.Frame(x: Double(frame.minX), width: Double(frame.width))
          }
      }
    }
    .coordinateSpace(.named(Self.space))
    .contentShape(.rect)
    .gesture(
      DragGesture(minimumDistance: 0)
        .onChanged { value in
          let touched = hitSection(at: value.location.x)
          if pressed != touched { pressed = touched }
        }
        .onEnded { value in
          pressed = nil
          if let touched = hitSection(at: value.location.x) { choose(touched) }
        }
    )
    .accessibilityElement(children: .contain)
  }

  private func segment(_ item: LibrarySection, named: Bool) -> some View {
    let selected = item == section
    return HStack(spacing: LibrarySwitcherFit.nameGap) {
      Image(systemName: item.systemImage)
        .font(.system(size: LibrarySwitcherFit.glyph))
      if named {
        Text(item.title)
          .font(.body.weight(.semibold))
          .lineLimit(1)
          .dynamicTypeSize(...DynamicTypeSize.xxLarge)
      }
    }
    .foregroundStyle(selected ? HierarchicalShapeStyle.primary : .secondary)
    .pressEffect(.glyphOnGlass, isPressed: pressed == item && !selected)
    .padding(.horizontal, named ? LibrarySwitcherFit.namePadding : 0)
    .frame(minWidth: LibrarySwitcherFit.target, minHeight: LibrarySwitcherFit.target)
    .background {
      if selected {
        Capsule().fill(.fill.tertiary)
      }
    }
    .contentShape(.rect)
    .accessibilityElement(children: .ignore)
    .accessibilityLabel(Text(item.title))
    .accessibilityAddTraits(selected ? [.isButton, .isSelected] : .isButton)
    .accessibilityAction { choose(item) }
  }

  private func hitSection(at x: CGFloat) -> LibrarySection? {
    let sections = LibrarySection.allCases
    guard let index = LibrarySwitcherFit.segment(at: Double(x), frames: sections.map { frames[$0] }), sections.indices.contains(index) else { return nil }
    return sections[index]
  }

  private func choose(_ item: LibrarySection) {
    guard item != section else { return }
    _ = haptics?.play(.selection)
    withAnimation(Motion.snap.animation) { section = item }
  }
}
#endif
