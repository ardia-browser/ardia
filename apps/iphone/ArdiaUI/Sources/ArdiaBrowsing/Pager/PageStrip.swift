#if canImport(UIKit)
import ArdiaDesign
import ArdiaShell
import ArdiaWeb
import SwiftUI

struct PageStrip<Slot: View>: View {
  let pager: BarPager
  let line: [CoreTab]
  let index: Int
  let corner: CGFloat
  let deckIdle: Bool
  let sheetOpen: Bool
  @ViewBuilder let slot: (CoreTab, Bool, Bool) -> Slot
  @Environment(\.accessibilityReduceMotion) private var reduceMotion

  var body: some View {
    ZStack {
      ForEach(slots, id: \.tab.id) { entry in
        slot(entry.tab, entry.step == 0, entry.step == 0 && isAtRest)
          .modifier(StripPlacement(pager: pager, step: entry.step, corner: corner, reduceMotion: reduceMotion))
      }
    }
  }

  private var isAtRest: Bool {
    !pager.isMoving && !pager.isHeld && deckIdle && !sheetOpen
  }

  private var slots: [Entry] {
    guard line.indices.contains(index) else { return [] }
    return pager.visible.compactMap { step in
      let position = index + step
      return line.indices.contains(position) ? Entry(step: step, tab: line[position]) : nil
    }
  }

  private struct Entry {
    let step: Int
    let tab: CoreTab
  }
}

private struct StripPlacement: ViewModifier {
  static let edgeShadow: CGFloat = 0.26
  static let edgeShadowRadius: CGFloat = 18

  let pager: BarPager
  let step: Int
  let corner: CGFloat
  let reduceMotion: Bool

  func body(content: Content) -> some View {
    let moving = pager.isMoving || pager.isHeld
    let pose = PagerPose.pose(
      step: step, origin: moving ? pager.origin : 0, offset: pager.value, stride: pager.stride,
      before: pager.before, after: pager.after, reduceMotion: reduceMotion
    )
    let shape = RoundedRectangle(cornerRadius: moving ? corner : 0, style: .continuous)
    content
      .overlay { Color.black.opacity(pose.dim).allowsHitTesting(false) }
      .clipShape(shape)
      .background {
        if pose.shadow > 0 {
          shape.fill(.black).shadow(color: .black.opacity(Self.edgeShadow * pose.shadow), radius: Self.edgeShadowRadius)
        }
      }
      .scaleEffect(pose.scale)
      .offset(x: pose.x)
      .zIndex(pose.onTop ? 1 : 0)
      .allowsHitTesting(!moving && step == 0)
      .accessibilityHidden(step != 0)
  }
}

struct PageSlot: View {
  let core: CoreTab
  let tab: WebTab?
  let isCurrent: Bool
  let isLive: Bool
  let snapshots: any TabSnapshotProviding
  let topInset: CGFloat
  let bottomInset: CGFloat

  @Environment(\.tabTitles) private var tabTitles

  var body: some View {
    ZStack {
      if let tab, tab.webView != nil {
        WebPageView(tab: tab, topInset: topInset, bottomInset: bottomInset, isLive: isLive)
          .id(tab.state.isLoaded ? "loaded" : "unloaded")
      }
      if PageCover.isShown(hasPainted: tab?.state.hasPainted ?? false, isOnScreen: tab?.state.isOnScreen ?? false) {
        PageCover(core: core, page: tab?.state, image: snapshots.snapshot(for: core.id), storedTitle: tabTitles?.storedTitle(for: core.id))
          .transition(.asymmetric(insertion: .identity, removal: .opacity.animation(Motion.fade)))
      }
    }
  }
}
#endif
