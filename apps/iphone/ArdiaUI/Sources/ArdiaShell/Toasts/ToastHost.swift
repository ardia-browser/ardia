import ArdiaDesign
import SwiftUI

public struct ToastHost: View {
  let center: ToastCenter
  let anchor: ToastAnchor
  let miniPlayerShowing: Bool
  let keyboardHeight: CGFloat
  let screen: CGSize
  let safeArea: EdgeInsets

  @Environment(\.accessibilityReduceMotion) private var reduceMotion
  @Environment(\.scenePhase) private var scenePhase
  @State private var keyboardWasUpOnArrival = false

  public init(center: ToastCenter, anchor: ToastAnchor, miniPlayerShowing: Bool, keyboardHeight: CGFloat, screen: CGSize, safeArea: EdgeInsets) {
    self.center = center
    self.anchor = anchor
    self.miniPlayerShowing = miniPlayerShowing
    self.keyboardHeight = keyboardHeight
    self.screen = screen
    self.safeArea = safeArea
  }

  public var body: some View {
    let placement = ToastPlacement.resolve(
      screen: screen,
      safeArea: safeArea,
      anchor: anchor,
      miniPlayerShowing: miniPlayerShowing,
      keyboardHeight: keyboardHeight,
      keyboardWasUpOnArrival: keyboardWasUpOnArrival
    )
    ZStack(alignment: placement.isTop ? .top : .bottom) {
      Color.clear
      if let toast = center.current {
        ToastCard(toast: toast, center: center, edge: placement.isTop ? .top : .bottom, exitTravel: ToastTokens.minHeight + placement.offset)
          .padding(.horizontal, placement.side)
          .padding(placement.isTop ? .top : .bottom, placement.offset)
          .transition(transition(top: placement.isTop))
          .id(toast.key)
      }
    }
    .transaction(value: center.current?.key) { [leaving = center.current == nil] transaction in
      guard transaction.animation == nil, !transaction.disablesAnimations else { return }
      transaction.animation = leaving ? Motion.fade : Motion.layout.animation(reduceMotion: reduceMotion)
    }
    .onChange(of: center.generation) { _, _ in
      keyboardWasUpOnArrival = keyboardHeight > 0
      if let toast = center.current {
        AccessibilityNotification.Announcement(toast.announcement).post()
      }
    }
    .onChange(of: scenePhase) { _, phase in
      if phase == .active { center.release() } else { center.hold() }
    }
  }

  private func transition(top: Bool) -> AnyTransition {
    if reduceMotion { return .opacity }
    let away: CGFloat = top ? -1 : 1
    return .asymmetric(
      insertion: .offset(y: away * ToastTokens.enterOffset).combined(with: .scale(scale: ToastTokens.enterScale, anchor: top ? .top : .bottom)).combined(with: .opacity),
      removal: .offset(y: away * ToastTokens.exitDrop).combined(with: .opacity)
    )
  }
}

extension ToastPlacement {
  var isTop: Bool {
    if case .top = edge { return true }
    return false
  }

  var offset: CGFloat {
    switch edge {
    case .top(let value), .bottom(let value): value
    }
  }
}

struct ToastCard: View {
  let toast: Toast
  let center: ToastCenter
  let edge: VerticalEdge
  let exitTravel: CGFloat

  @Environment(\.accessibilityReduceMotion) private var reduceMotion
  @Environment(\.accessibilityReduceTransparency) private var reduceTransparency
  @Environment(\.dynamicTypeSize) private var dynamicTypeSize
  @State private var drag: CGFloat = 0
  @State private var leaving = false
  @ScaledMetric(relativeTo: .subheadline) private var iconSize = ToastTokens.iconSize

  var body: some View {
    let layout = dynamicTypeSize.isAccessibilitySize
      ? AnyLayout(VStackLayout(alignment: .leading, spacing: ToastTokens.textSpacing))
      : AnyLayout(HStackLayout(alignment: .center, spacing: ToastTokens.actionSpacing))
    layout {
      HStack(alignment: .firstTextBaseline, spacing: ToastTokens.spacing) {
        Image(systemName: toast.systemImage)
          .font(.system(size: iconSize, weight: .semibold))
          .symbolRenderingMode(toast.tone == .warning ? .multicolor : .monochrome)
          .foregroundStyle(.primary)
          .symbolSwap()
        VStack(alignment: .leading, spacing: ToastTokens.textSpacing) {
          Text(toast.title)
            .font(.subheadline.weight(.semibold))
          if let detail = toast.detail {
            Text(detail)
              .font(.footnote)
              .foregroundStyle(.secondary)
          }
        }
        .fixedSize(horizontal: false, vertical: true)
        .contentTransition(.opacity)
        .animation(Motion.crossfade.animation, value: toast.title)
      }
      .padding(.vertical, ToastTokens.verticalPadding)
      if let action = toast.action {
        Button(action.title) { center.runAction() }
          .font(.subheadline.weight(.semibold))
          .foregroundStyle(.tint)
          .padding(.horizontal, ToastTokens.actionPadding)
          .frame(minWidth: HitTarget.minimum, minHeight: HitTarget.minimum)
          .contentShape(.rect)
          .buttonStyle(.borderless)
      }
    }
    .frame(maxWidth: dynamicTypeSize.isAccessibilitySize ? .infinity : nil, alignment: .leading)
    .padding(.leading, ToastTokens.leadingPadding)
    .padding(.trailing, toast.action == nil ? ToastTokens.trailingPadding : ToastTokens.actionTrailingPadding)
    .frame(minHeight: ToastTokens.minHeight)
    .background { surface }
    .offset(y: drag)
    .opacity(leaving ? 0 : 1)
    .allowsHitTesting(!leaving)
    .contentShape(.rect(cornerRadius: ToastTokens.corner, style: .continuous))
    .gesture(dragToDismiss)
    .accessibilityElement(children: .combine)
    .accessibilityAddTraits(.isStaticText)
    .accessibilityActions {
      if let action = toast.action {
        Button(action.title) { center.runAction() }
      }
      Button("Dismiss") { center.dismiss() }
    }
  }

  private var away: CGFloat { edge == .top ? -1 : 1 }

  @ViewBuilder
  private var surface: some View {
    let shape = RoundedRectangle(cornerRadius: ToastTokens.corner, style: .continuous)
    if reduceTransparency {
      shape
        .fill(ToastTokens.plate.color)
        .overlay { shape.strokeBorder(ToastTokens.border.color, lineWidth: 1 / 3) }
        .shadow(color: ToastTokens.shadow.color, radius: ToastTokens.shadowRadius, y: ToastTokens.shadowY)
    } else {
      Color.clear.glassEffect(.regular, in: shape)
    }
  }

  private var dragToDismiss: some Gesture {
    DragGesture(minimumDistance: 4)
      .onChanged { value in
        center.hold()
        drag = ToastCard.follow(translation: value.translation.height, edge: edge)
      }
      .onEnded { value in
        let y = value.translation.height
        let projected = value.velocity.height * ToastTokens.projectionFactor
        if ToastCard.dismisses(translation: y, projected: projected, edge: edge) {
          leave(from: drag, velocity: value.velocity.height)
        } else {
          withAnimation(Motion.handoff.animation) { drag = 0 }
          center.release()
        }
      }
  }

  private func leave(from offset: CGFloat, velocity: CGFloat) {
    let key = toast.key
    let target = away * (max(away * offset, 0) + exitTravel)
    let animation = reduceMotion ? Motion.fade : Motion.handoff.animation(velocity: away * velocity, over: max(away * (target - offset), 1))
    withAnimation(animation) {
      if !reduceMotion { drag = target }
      leaving = true
    } completion: {
      var instant = Transaction()
      instant.disablesAnimations = true
      withTransaction(instant) { center.dismiss(key: key) }
    }
  }

  static func follow(translation: CGFloat, edge: VerticalEdge) -> CGFloat {
    let away: CGFloat = edge == .top ? -1 : 1
    return away * translation < 0 ? translation * ToastTokens.towardResistance : translation
  }

  static func dismisses(translation: CGFloat, projected: CGFloat, edge: VerticalEdge) -> Bool {
    let away: CGFloat = edge == .top ? -1 : 1
    return away * translation > ToastTokens.dismissDistance || away * projected > ToastTokens.dismissProjection
  }
}
