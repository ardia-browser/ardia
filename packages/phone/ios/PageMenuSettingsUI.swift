import ExpoModulesCore
import ExpoUI
import SwiftUI

final class PageZoomStepperProps: UIBaseViewProps {
  @Field var percent: String = ""
  @Field var enabled: Bool = true
  var onStep = EventDispatcher()
}

struct PageZoomStepperView: ExpoSwiftUI.View {
  @ObservedObject var props: PageZoomStepperProps

  var body: some View {
    Stepper("Page Zoom", onIncrement: { props.onStep(["direction": 1]) }, onDecrement: { props.onStep(["direction": -1]) })
      .labelsHidden()
      .accessibilityValue(Text(verbatim: props.percent))
      .disabled(!props.enabled)
  }
}

struct NavigationBarHiddenModifier: ViewModifier, Record {
  @Field var hidden: Bool = false

  func body(content: Content) -> some View {
    content.toolbar(hidden ? .hidden : .automatic, for: .navigationBar)
  }
}
