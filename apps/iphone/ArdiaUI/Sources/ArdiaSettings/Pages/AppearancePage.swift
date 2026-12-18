#if os(iOS)
import ArdiaDesign
import ArdiaShell
import SwiftUI

struct AppearancePage: View {
  let services: any SettingsServices
  @Environment(AppModel.self) private var model
  @Environment(\.accessibilityReduceTransparency) private var reduceTransparency
  @Environment(\.startPreferences) private var startPreferences
  @State private var clarityDraft: GlassClarity?

  var body: some View {
    let storedClarity = GlassClarity(services.number(.glassClarity))
    let clarity = clarityDraft ?? storedClarity
    let look = model.spaceLook
    let editedPreset = services.text(.color).flatMap(SpacePreset.init(rawValue:)).flatMap { services.editedPreset($0) == nil ? nil : $0 }
    Form {
      Section {
        AppearancePreview(look: look, clarity: clarity, matchesPage: services.bool(.barMatchesPage), tinted: services.choice(.barTint, as: BarTint.self) == .bar)
          .padding(.vertical, Spacing.hairline)
      }
      Section(String(localized: "Color")) {
        SwatchGrid(services: services, selected: services.selectedSwatch(shown: look)) { choice in
          if choice == ThemeChoice.custom {
            services.chooseCustomTheme(shown: look)
          } else {
            services.set(.color, to: .text(choice))
          }
        }
        if services.themes != nil {
          NavigationLink(String(localized: "Edit Theme"), value: SettingsPage.theme)
          if let editedPreset {
            Button(String(localized: "Reset to \(editedPreset.name)")) { services.resetPresetTheme(editedPreset) }
          }
        }
        if services.sync.isEnabled {
          Toggle(String(localized: "Match My Mac"), isOn: Binding(get: { services.value(.color) == .unset }, set: { services.matchMyMac($0, shown: look) }))
        }
      }
      Section {
        ClaritySlider(stored: storedClarity, draft: $clarityDraft) { services.set(.glassClarity, to: .number($0.value)) }
          .disabled(reduceTransparency)
      } header: {
        Text("Glass")
      } footer: {
        if reduceTransparency { Text("Reduce Transparency makes the bar opaque.") }
      }
      Section {
        Toggle(String(localized: "Match Bar to Page"), isOn: services.binding(.barMatchesPage))
        Picker(String(localized: "Bar Tint"), selection: services.choiceBinding(.barTint, as: BarTint.self)) {
          ForEach(BarTint.allCases) { Text($0.title).tag($0) }
        }
        .pickerStyle(.menu)
        .tint(.secondary)
      }
      Section {
        Picker(String(localized: "Light or Dark"), selection: Binding(
          get: { SchemeChoice.shown(services.choice(.schemeChoice, as: SchemeChoice.self), syncs: services.offers.sync) },
          set: { services.setChoice(.schemeChoice, $0) }
        )) {
          ForEach(SchemeChoice.offered(syncs: services.offers.sync)) { Text($0.title).tag($0) }
        }
        .pickerStyle(.inline)
        .labelsHidden()
      } header: {
        Text("Light or Dark")
      }
      if let startPreferences {
        StartPageSections(store: startPreferences, spaceLook: look)
      }
      if services.offers.appIcons {
        Section {
          NavigationLink(value: SettingsPage.appIcon) {
            LabeledContent(String(localized: "App Icon"), value: services.appIcon.summary)
          }
        }
      }
    }
    .settingsChrome(SettingsPage.appearance.title)
  }
}

struct StartPageSections: View {
  let store: StartPreferencesStore
  let spaceLook: SpaceLook

  var body: some View {
    Section {
      StartBackdropGrid(store: store, spaceLook: spaceLook)
    } header: {
      Text("Start Page")
    } footer: {
      Text("Space follows the colors of the Space you’re in.")
    }
    Section {
      ForEach(StartSection.allCases) { section in
        Toggle(isOn: shown(section)) {
          Label(section.title, systemImage: section.systemImage)
        }
      }
    } header: {
      Text("Start Page Sections")
    } footer: {
      Text("Sections stay hidden in Incognito and while you search.")
    }
  }

  private func shown(_ section: StartSection) -> Binding<Bool> {
    Binding(
      get: { store.preferences.shows(section) },
      set: { shown in withAnimation(Motion.snap.animation) { store.set(section, shown: shown) } }
    )
  }
}

struct StartBackdropGrid: View {
  let store: StartPreferencesStore
  let spaceLook: SpaceLook
  @Environment(\.colorScheme) private var scheme
  @ScaledMetric(relativeTo: .caption) private var swatch: CGFloat = 60

  var body: some View {
    LazyVGrid(columns: [GridItem(.adaptive(minimum: swatch), spacing: Spacing.small)], spacing: Spacing.small) {
      ForEach(StartBackdrop.curated, id: \.self) { backdrop in
        choice(backdrop)
      }
    }
    .padding(.vertical, Spacing.tight)
    .sensoryFeedback(.selection, trigger: store.preferences.backdrop)
  }

  private func choice(_ backdrop: StartBackdrop) -> some View {
    let selected = store.preferences.backdrop == backdrop
    let shape = RoundedRectangle(cornerRadius: Radius.control, style: .continuous)
    return Button {
      withAnimation(Motion.snap.animation) { store.setBackdrop(backdrop) }
    } label: {
      VStack(spacing: Spacing.hairline) {
        SpaceGradient(look: backdrop.look(space: spaceLook), incognito: false, dark: scheme == .dark)
          .frame(height: swatch)
          .clipShape(shape)
          .overlay {
            shape.strokeBorder(selected ? AnyShapeStyle(.tint) : AnyShapeStyle(.separator), lineWidth: selected ? Spacing.scale[2] : Spacing.scale[1])
          }
          .overlay {
            if backdrop == .space {
              Image(systemName: "square.stack.3d.up")
                .textRole(.caption)
                .foregroundStyle(.primary)
                .padding(Spacing.hairline)
                .background(.thinMaterial, in: .circle)
            }
          }
        Text(backdrop.title)
          .textRole(.tiny)
          .foregroundStyle(selected ? .primary : .secondary)
          .lineLimit(1)
      }
    }
    .buttonStyle(.ardiaFilled)
    .accessibilityLabel(Text(backdrop.title))
    .accessibilityAddTraits(selected ? [.isButton, .isSelected] : .isButton)
  }
}

struct ClaritySlider: View {
  let stored: GlassClarity
  @Binding var draft: GlassClarity?
  let commit: (GlassClarity) -> Void

  var body: some View {
    let shown = draft ?? stored
    VStack(spacing: Spacing.tight) {
      HStack {
        Text("Clarity")
        Spacer(minLength: Spacing.small)
        Text(shown.title())
          .foregroundStyle(.secondary)
          .monospacedDigit()
      }
      .accessibilityHidden(true)
      Slider(value: Binding(get: { shown.value }, set: { draft = GlassClarity($0) })) {
        Text("Glass Clarity")
      } onEditingChanged: { editing in
        if !editing { settle() }
      }
      .accessibilityValue(Text(shown.title()))
      .accessibilityAdjustableAction { direction in
        switch direction {
        case .increment: commit(shown.stepped(true))
        case .decrement: commit(shown.stepped(false))
        @unknown default: break
        }
      }
      HStack {
        Text("Frosted")
        Spacer(minLength: Spacing.small)
        Text("Clear")
      }
      .font(.footnote)
      .foregroundStyle(.secondary)
      .accessibilityHidden(true)
    }
    .padding(.vertical, Spacing.tight)
    .onDisappear(perform: settle)
  }

  private func settle() {
    guard let draft else { return }
    self.draft = nil
    if draft != stored { commit(draft) }
  }
}

struct SwatchGrid: View {
  let services: any SettingsServices
  let selected: String?
  let pick: (String) -> Void

  private static let rainbow = stride(from: 0.0, through: 1.0, by: 1.0 / 6).map { HSL(hue: $0.truncatingRemainder(dividingBy: 1), saturation: 0.7, lightness: 0.6).rgb }

  var body: some View {
    let presets = SpacePreset.allCases
    Grid(horizontalSpacing: 0, verticalSpacing: Spacing.hairline) {
      GridRow {
        ForEach(presets.prefix(5), id: \.self) { swatch($0) }
      }
      GridRow {
        ForEach(presets.dropFirst(5), id: \.self) { swatch($0) }
        if services.themes != nil { customSwatch }
      }
    }
    .padding(.vertical, Spacing.hairline)
    .sensoryFeedback(.selection, trigger: selected)
  }

  private func swatch(_ preset: SpacePreset) -> some View {
    let edited = services.editedPreset(preset)
    let ring = edited.flatMap { RGB(hexString: $0.accent) } ?? preset.swatch
    let fill = edited.map { gradient($0.palette.compactMap(RGB.init(hexString:))) } ?? AnyShapeStyle(RGBA(preset.swatch).color)
    return choice(preset.rawValue, fill: fill, ring: RGBA(ring).color, label: edited == nil ? preset.name : String(localized: "\(preset.name), edited"))
  }

  private var customSwatch: some View {
    let saved = services.text(.customTheme).flatMap { services.themes?.own(color: ThemeChoice.custom, custom: $0, presets: nil, dark: false) }
    let ring = saved.flatMap { RGB(hexString: $0.accent) }.map { RGBA($0).color } ?? Color.gray
    return choice(ThemeChoice.custom, fill: gradient(saved?.palette.compactMap(RGB.init(hexString:)) ?? Self.rainbow), ring: ring, label: String(localized: "Custom"))
  }

  private func gradient(_ colors: [RGB]) -> AnyShapeStyle {
    let stops = colors.count == 1 ? colors + colors : colors
    return AnyShapeStyle(LinearGradient(colors: stops.map { RGBA($0).color }, startPoint: .topLeading, endPoint: .bottomTrailing))
  }

  private func choice(_ id: String, fill: AnyShapeStyle, ring: Color, label: String) -> some View {
    Button { pick(id) } label: {
      Swatch(fill: fill, ring: ring, isSelected: selected == id)
        .frame(maxWidth: .infinity)
    }
    .buttonStyle(.ardiaFilled)
    .accessibilityLabel(Text(label))
    .accessibilityAddTraits(selected == id ? .isSelected : [])
  }
}

struct Swatch: View {
  let fill: AnyShapeStyle
  let ring: Color
  let isSelected: Bool

  var body: some View {
    Circle()
      .fill(fill)
      .frame(width: 26, height: 26)
      .padding(5)
      .overlay {
        if isSelected { Circle().strokeBorder(ring, lineWidth: 2) }
      }
      .frame(minHeight: 44)
      .contentShape(.rect)
      .animation(Motion.snap.animation, value: isSelected)
  }
}

struct AppearancePreview: View {
  let look: SpaceLook
  let clarity: GlassClarity
  let matchesPage: Bool
  let tinted: Bool
  @Environment(\.colorScheme) private var colorScheme

  var body: some View {
    let pageDark = colorScheme == .light
    let page = pageDark ? ColorRoles.previewDarkPage.color : Color.white
    let ink = pageDark ? Color.white : Color.black
    VStack(spacing: 0) {
      VStack(alignment: .leading, spacing: 10) {
        Capsule().fill(ink.opacity(0.85)).frame(width: 170, height: 13)
        Rectangle().fill(ink.opacity(0.14)).frame(height: 1)
        Capsule().fill(ink.opacity(0.16)).frame(width: 270, height: 8)
        Capsule().fill(RGBA(look.swatch).color.opacity(0.45)).frame(width: 290, height: 8)
        Capsule().fill(ink.opacity(0.16)).frame(width: 215, height: 8)
      }
      .padding(Spacing.page)
      .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
      .background(page)
      MiniBar(clarity: clarity, tint: tinted ? SpaceInk.glassTint(for: look, incognito: false)?.color : nil, dark: matchesPage ? pageDark : colorScheme == .dark)
        .padding(Spacing.small)
        .frame(height: 72)
        .frame(maxWidth: .infinity)
        .background(RGBA(look.swatch).color)
    }
    .frame(height: 184)
    .clipShape(.rect(cornerRadius: Radius.card, style: .continuous))
    .accessibilityElement()
    .accessibilityLabel(Text(label))
    .accessibilityAddTraits(.isImage)
  }

  private var label: String {
    var parts = [String(localized: "Preview"), String(localized: "Clarity \(clarity.title())")]
    if tinted { parts.append(String(localized: "Tinted Bar")) }
    parts.append(matchesPage ? String(localized: "Match Bar to Page on") : String(localized: "Match Bar to Page off"))
    return parts.joined(separator: ", ")
  }
}

struct MiniBar: View {
  let clarity: GlassClarity
  let tint: Color?
  let dark: Bool
  @Environment(\.accessibilityReduceTransparency) private var reduceTransparency

  var body: some View {
    HStack(spacing: Spacing.tight) {
      circle("chevron.left")
      HStack(spacing: 6) {
        Image(systemName: "lock.fill").font(.system(size: 10))
        Text(verbatim: "ardia.dev").font(.system(size: 17))
        Spacer(minLength: 0)
        Image(systemName: "ellipsis").font(.system(size: 13))
      }
      .padding(.horizontal, Spacing.small)
      .frame(height: 46)
      .background { surface(Capsule()) }
      circle("plus")
    }
    .foregroundStyle(dark ? .white : .black)
    .environment(\.colorScheme, dark ? .dark : .light)
  }

  private func circle(_ systemImage: String) -> some View {
    Image(systemName: systemImage)
      .font(.system(size: 14, weight: .medium))
      .frame(width: 46, height: 46)
      .background { surface(Circle()) }
  }

  private func surface(_ shape: some Shape) -> some View {
    Color.clear
      .glassEffect(clarity.glass.tint(tint), in: shape)
      .overlay {
        if !reduceTransparency { shape.fill(clarity.veilColor(dark: dark)) }
      }
  }
}

struct AppIconPage: View {
  let services: any SettingsServices
  @Environment(\.settingsActions) private var actions
  @Environment(\.dynamicTypeSize) private var dynamicTypeSize
  @State private var style: AppIcon.Style?
  @State private var chosen: AppIcon?

  var body: some View {
    let current = chosen ?? services.appIcon
    let shownStyle = style ?? current.style
    let columns = dynamicTypeSize.isAccessibilitySize ? 2 : 4
    Form {
      Section {
        Picker(String(localized: "Style"), selection: Binding(get: { shownStyle }, set: { style = $0 })) {
          ForEach(AppIcon.Style.allCases) { Text($0.title).tag($0) }
        }
        .pickerStyle(.segmented)
        .labelsHidden()
        .listRowBackground(Color.clear)
        .listRowInsets(EdgeInsets())
      }
      Section {
        LazyVGrid(columns: Array(repeating: GridItem(.flexible(), spacing: Spacing.small, alignment: .top), count: columns), spacing: Spacing.medium) {
          ForEach(AppIcon.choices(in: shownStyle)) { icon in
            AppIconChoiceButton(icon: icon, isSelected: icon == current) { choose(icon) }
          }
        }
        .padding(.vertical, Spacing.small)
      }
    }
    .sensoryFeedback(.selection, trigger: current)
    .settingsChrome(SettingsPage.appIcon.title)
  }

  private func choose(_ icon: AppIcon) {
    guard icon != (chosen ?? services.appIcon) else { return }
    let previous = chosen
    chosen = icon
    Task {
      if !(await actions.runAndWait(.setAppIcon(icon))) { chosen = previous }
    }
  }
}

struct AppIconChoiceButton: View {
  let icon: AppIcon
  let isSelected: Bool
  let action: () -> Void
  @ScaledMetric(relativeTo: .body) private var side: CGFloat = 60

  private static let ringGap: CGFloat = Spacing.hairline

  private func artwork(tile: CGFloat) -> some View {
    let inner = RoundedRectangle(cornerRadius: tile * 0.225, style: .continuous)
    let outer = RoundedRectangle(cornerRadius: tile * 0.225 + Self.ringGap, style: .continuous)
    return Image(icon.previewName)
      .resizable()
      .interpolation(.high)
      .frame(width: tile, height: tile)
      .clipShape(inner)
      .overlay { inner.strokeBorder(.separator, lineWidth: 0.5) }
      .padding(Self.ringGap)
      .overlay { outer.strokeBorder(.tint, lineWidth: 2.5).opacity(isSelected ? 1 : 0) }
      .animation(Motion.snap.animation, value: isSelected)
  }

  var body: some View {
    let tile = min(side, 96)
    Button(action: action) {
      VStack(spacing: Spacing.tight) {
        artwork(tile: tile)
        Text(icon.artwork.title)
          .font(.footnote)
          .foregroundStyle(isSelected ? AnyShapeStyle(.primary) : AnyShapeStyle(.secondary))
          .multilineTextAlignment(.center)
      }
      .frame(maxWidth: .infinity)
      .contentShape(.rect)
    }
    .buttonStyle(.ardiaFilled)
    .accessibilityLabel(Text(icon.summary))
    .accessibilityAddTraits(isSelected ? .isSelected : [])
  }
}
#endif
