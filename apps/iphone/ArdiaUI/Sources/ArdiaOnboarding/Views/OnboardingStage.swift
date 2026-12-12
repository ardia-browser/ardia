import ArdiaDesign
import ArdiaShell
import SwiftUI

struct OnboardingStage: View {
  let model: AppModel

  @State private var controller: OnboardingController
  @State private var layers: [StepLayer]
  @Environment(\.accessibilityReduceMotion) private var reduceMotion
  @Environment(\.colorScheme) private var colorScheme

  init(model: AppModel, settings: any OnboardingSettings, haptics: Haptics?) {
    self.model = model
    let controller = OnboardingController(model: model, settings: settings, haptics: haptics)
    _controller = State(initialValue: controller)
    _layers = State(initialValue: [StepLayer(step: controller.step, enterOffset: 0)])
  }

  var body: some View {
    ZStack {
      ForEach(layers) { layer in
        OnboardingStepView(step: layer.step, isLive: !layer.isLeaving)
          .offset(x: layer.exitOffset)
          .opacity(layer.isLeaving ? 0 : 1)
          .allowsHitTesting(!layer.isLeaving)
          .accessibilityHidden(layer.isLeaving)
          .transition(layer.isLeaving ? .identity : .asymmetric(insertion: .offset(x: layer.enterOffset).combined(with: .opacity), removal: .identity))
      }
    }
    .background {
      Rectangle()
        .fill(OnboardingInk.background(for: controller.step).style)
        .animation(OnboardingMotion.step(reduceMotion: reduceMotion), value: controller.step)
        .ignoresSafeArea()
    }
    .environment(controller)
    .environment(\.onboardingAccent, SpaceInk.accent(for: model.spaceLook, dark: colorScheme == .dark))
    .accessibilityAction(.escape, controller.back)
    .onAppear(perform: controller.start)
    .onChange(of: controller.step) { _, step in show(step) }
    .onChange(of: model.onboardingStep) { controller.restoreFromModel() }
    .onChange(of: model.shell.isPresenting) { _, presenting in controller.presentationChanged(isPresenting: presenting) }
  }

  private func show(_ step: OnboardingStep) {
    let travel = OnboardingMotion.travel(forward: controller.isForward, reduceMotion: reduceMotion)
    layers.removeAll { $0.isLeaving || $0.step == step }
    let departing = Set(layers.map(\.step))
    withAnimation(OnboardingMotion.step(reduceMotion: reduceMotion)) {
      for index in layers.indices {
        layers[index].isLeaving = true
        layers[index].exitOffset = -travel
      }
      layers.append(StepLayer(step: step, enterOffset: travel))
    } completion: {
      layers.removeAll { $0.isLeaving && departing.contains($0.step) }
    }
  }
}
