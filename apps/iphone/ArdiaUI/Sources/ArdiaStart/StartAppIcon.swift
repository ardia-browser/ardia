import ArdiaDesign
import SwiftUI
#if canImport(UIKit)
import UIKit
#endif

nonisolated enum StartIconMetrics {
  static let side: CGFloat = 128
  static let corner: CGFloat = 128 * 0.225
  static let fill = Color(red: 0xF8 / 255, green: 0xF3 / 255, blue: 0xE1 / 255)
}

struct StartAppIcon: View {
  let incognito: Bool
  let open: () -> Void

  @Environment(\.accessibilityReduceMotion) private var reduceMotion
  @State private var offset = CGSize.zero
  @State private var lifted = false
  @GestureState private var pressed = false

  var body: some View {
    let shape = RoundedRectangle(cornerRadius: StartIconMetrics.corner, style: .continuous)
    artwork
      .frame(width: StartIconMetrics.side, height: StartIconMetrics.side)
      .background(StartIconMetrics.fill, in: shape)
      .clipShape(shape)
      .shadow(color: .black.opacity(0.12), radius: 10, y: 4)
      .opacity(pressed ? 0.85 : 1)
      .scaleEffect(lifted && !reduceMotion ? StartIconToy.liftScale : 1)
      .rotationEffect(.degrees(reduceMotion ? 0 : StartIconToy.tilt(for: offset)))
      .offset(offset)
      .contentShape(shape)
      .gesture(drag)
      .simultaneousGesture(TapGesture().onEnded(open))
      .accessibilityElement()
      .accessibilityLabel(incognito ? "New Incognito Tab" : "New Tab")
      .accessibilityAddTraits(.isButton)
      .accessibilityAction { open() }
  }

  @ViewBuilder
  private var artwork: some View {
    #if canImport(UIKit)
    if let image = UIImage(named: "StartAppIcon") {
      Image(uiImage: image).resizable().interpolation(.high).scaledToFill()
    } else {
      StartIconMetrics.fill
    }
    #else
    StartIconMetrics.fill
    #endif
  }

  private var drag: some Gesture {
    DragGesture(minimumDistance: StartIconToy.minimumDrag)
      .updating($pressed) { _, state, _ in state = true }
      .onChanged { value in
        if !lifted, !reduceMotion {
          withAnimation(.spring(response: 0.18, dampingFraction: 1)) { lifted = true }
        }
        offset = StartIconToy.offset(for: value.translation)
      }
      .onEnded { value in
        if reduceMotion {
          withAnimation(.easeOut(duration: 0.2)) {
            offset = .zero
            lifted = false
          }
          return
        }
        let speed = hypot(value.velocity.width, value.velocity.height) * StartIconToy.give
        let distance = max(hypot(offset.width, offset.height), 1)
        withAnimation(.interpolatingSpring(mass: 1, stiffness: pow(2 * .pi / 0.55, 2), damping: 2 * 0.5 * (2 * .pi / 0.55), initialVelocity: speed / distance)) {
          offset = .zero
          lifted = false
        }
      }
  }
}
