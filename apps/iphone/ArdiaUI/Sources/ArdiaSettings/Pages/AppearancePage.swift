#if os(iOS)
import ArdiaDesign
import SwiftUI

struct AppearancePage: View {
  let services: any SettingsServices
  @Environment(\.accessibilityReduceTransparency) private var reduceTransparency

  private var color: SpacePreset? {
    services.text(.color).flatMap(SpacePreset.init(rawValue:))
  }

  var body: some View {
    let style = services.choice(.interfaceStyle, as: InterfaceStyle.self)
    let clarity = ClarityChoice(stored: services.number(.glassClarity))
    Form {
      Section {
        AppearancePreview(look: SpaceLook(preset: color ?? .plum), style: style, clarity: clarity, matchesPage: services.bool(.barMatchesPage))
          .padding(.vertical, 4)
      }
      Section {
        Text("Color")
          .listRowSeparator(.hidden, edges: .bottom)
        SwatchGrid(selected: color) { services.set(.color, to: .text($0.rawValue)) }
          .listRowSeparator(.hidden, edges: .top)
        if services.offers.sync {
          Toggle(String(localized: "Match My Mac"), isOn: Binding(get: { services.value(.color) == .unset }, set: { on in
            services.set(.color, to: on ? .unset : .text((color ?? .plum).rawValue))
          }))
        }
      }
      Section {
        StylePictures(selected: style, look: SpaceLook(preset: color ?? .plum)) { services.setChoice(.interfaceStyle, $0) }
      } header: {
        Text("Interface style")
      } footer: {
        Text("With Reduce Transparency on, the bar is opaque.")
      }
      if style == .glass {
        Section {
          Picker(String(localized: "Clarity"), selection: Binding(get: { clarity }, set: { services.set(.glassClarity, to: .number($0.stored)) })) {
            ForEach(ClarityChoice.allCases) { Text($0.title).tag($0) }
          }
          .pickerStyle(.segmented)
          .disabled(reduceTransparency)
        } header: {
          Text("Glass")
        } footer: {
          Text("Frosted blurs the page behind the bar. Clear lets more of it through.")
        }
      }
      Section {
        Toggle(String(localized: "Match Bar to Page"), isOn: services.binding(.barMatchesPage))
      } footer: {
        Text("When off, the bar stays light or dark with the app.")
      }
      Section {
        Picker(String(localized: "Bar Tint"), selection: services.choiceBinding(.barTint, as: BarTint.self)) {
          ForEach(BarTint.allCases) { Text($0.title).tag($0) }
        }
        .pickerStyle(.menu)
        .tint(.secondary)
        Toggle(String(localized: "Tint New Tab Menu"), isOn: services.binding(.tintNewTabMenu))
      } footer: {
        Text("Gives the bar’s glass the current Space’s color. The start page stays clear, since its background already has the color.")
      }
      Section {
        let scheme = services.choice(.schemeChoice, as: SchemeChoice.self)
        ForEach(SchemeChoice.allCases.filter { services.offers.sync || $0 != .matchMac }) { choice in
          CheckRow(title: choice.title, isChecked: scheme == choice || (!services.offers.sync && scheme == .matchMac && choice == .system)) { services.setChoice(.schemeChoice, choice) }
        }
      } header: {
        Text("Light or dark")
      } footer: {
        Text(SettingsCopy.schemeFooter(syncs: services.offers.sync))
      }
      if services.offers.appIcons {
        Section {
          NavigationLink(value: SettingsPage.appIcon) {
            LabeledContent(String(localized: "App Icon"), value: services.appIconName)
          }
        }
      }
    }
    .settingsChrome(SettingsPage.appearance.title)
  }
}

struct SwatchGrid: View {
  let selected: SpacePreset?
  let pick: (SpacePreset) -> Void

  private static let rainbow = AngularGradient(colors: [.red, .orange, .yellow, .green, .cyan, .blue, .purple, .red], center: .center)

  var body: some View {
    let presets = SpacePreset.allCases
    Grid(horizontalSpacing: 0, verticalSpacing: 4) {
      GridRow {
        ForEach(presets.prefix(5), id: \.self) { swatch($0) }
      }
      GridRow {
        ForEach(presets.dropFirst(5), id: \.self) { swatch($0) }
        Swatch(fill: AnyShapeStyle(Self.rainbow), ring: .purple, isSelected: false)
          .frame(maxWidth: .infinity)
          .accessibilityLabel(Text("Custom"))
      }
    }
    .padding(.vertical, 4)
  }

  private func swatch(_ preset: SpacePreset) -> some View {
    Button { pick(preset) } label: {
      Swatch(fill: AnyShapeStyle(RGBA(preset.swatch).color), ring: RGBA(preset.swatch).color, isSelected: (selected ?? .plum) == preset)
        .frame(maxWidth: .infinity)
    }
    .buttonStyle(.plain)
    .accessibilityLabel(Text(preset.name))
    .accessibilityAddTraits((selected ?? .plum) == preset ? .isSelected : [])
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
      .animation(.spring(response: 0.2, dampingFraction: 1), value: isSelected)
  }
}

struct StylePictures: View {
  let selected: InterfaceStyle
  let look: SpaceLook
  let pick: (InterfaceStyle) -> Void

  var body: some View {
    HStack(spacing: 16) {
      ForEach(InterfaceStyle.allCases) { style in
        Button { pick(style) } label: {
          VStack(spacing: 8) {
            StyleThumb(style: style, look: look)
              .frame(height: 96)
              .clipShape(.rect(cornerRadius: 12, style: .continuous))
              .overlay {
                RoundedRectangle(cornerRadius: 12, style: .continuous).strokeBorder(.separator, lineWidth: 0.5)
              }
              .padding(3)
              .overlay {
                if selected == style {
                  RoundedRectangle(cornerRadius: 15, style: .continuous).strokeBorder(RGBA(SpaceInk.accent(for: look, dark: false).ink).color, lineWidth: 2.5)
                }
              }
            Text(style.title).font(.subheadline)
            ZStack {
              if selected == style {
                Circle().fill(.blue)
                Image(systemName: "checkmark").font(.system(size: 13, weight: .bold)).foregroundStyle(.white)
              } else {
                Circle().strokeBorder(.tertiary, lineWidth: 1.5)
              }
            }
            .frame(width: 22, height: 22)
          }
          .frame(maxWidth: .infinity)
          .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .accessibilityLabel(Text(style.title))
        .accessibilityAddTraits(selected == style ? [.isSelected, .isButton] : .isButton)
      }
    }
    .padding(.vertical, 8)
  }
}

struct StyleThumb: View {
  let style: InterfaceStyle
  let look: SpaceLook

  var body: some View {
    VStack(spacing: 0) {
      VStack(alignment: .leading, spacing: 5) {
        Capsule().fill(Color(white: 0.85)).frame(width: 70, height: 6)
        Capsule().fill(RGBA(look.swatch).color.opacity(0.45)).frame(width: 90, height: 6)
        Capsule().fill(Color(white: 0.3)).frame(width: 75, height: 6)
      }
      .padding(10)
      .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
      .background(Color(white: 0.11))
      Capsule()
        .fill(style == .glass ? RGBA(look.swatch).color.mix(with: .black, by: 0.4) : Color(white: 0.17))
        .frame(height: 20)
        .padding(.horizontal, 8)
        .padding(.vertical, 6)
        .frame(maxWidth: .infinity)
        .background(RGBA(look.swatch).color)
    }
    .environment(\.colorScheme, .dark)
  }
}

struct AppearancePreview: View {
  let look: SpaceLook
  let style: InterfaceStyle
  let clarity: ClarityChoice
  let matchesPage: Bool
  @Environment(\.colorScheme) private var colorScheme

  var body: some View {
    let pageDark = colorScheme == .light
    let page = pageDark ? Color(white: 0.11) : Color.white
    let ink = pageDark ? Color.white : Color.black
    VStack(spacing: 0) {
      VStack(alignment: .leading, spacing: 10) {
        Capsule().fill(ink.opacity(0.85)).frame(width: 170, height: 13)
        Rectangle().fill(ink.opacity(0.14)).frame(height: 1)
        Capsule().fill(ink.opacity(0.16)).frame(width: 270, height: 8)
        Capsule().fill(RGBA(look.swatch).color.opacity(0.45)).frame(width: 290, height: 8)
        Capsule().fill(ink.opacity(0.16)).frame(width: 215, height: 8)
      }
      .padding(16)
      .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
      .background(page)
      MiniBar(style: style, clarity: clarity, tint: RGBA(look.swatch).color, dark: matchesPage ? pageDark : colorScheme == .dark)
        .padding(12)
        .frame(height: 72)
        .frame(maxWidth: .infinity)
        .background(RGBA(look.swatch).color)
    }
    .frame(height: 184)
    .clipShape(.rect(cornerRadius: 16, style: .continuous))
    .accessibilityElement()
    .accessibilityLabel(Text(label))
    .accessibilityAddTraits(.isImage)
  }

  private var label: String {
    var parts = [String(localized: "Preview"), style.title]
    if style == .glass { parts.append(String(localized: "Clarity \(clarity.title)")) }
    parts.append(matchesPage ? String(localized: "Match Bar to Page on") : String(localized: "Match Bar to Page off"))
    return parts.joined(separator: ", ")
  }
}

struct MiniBar: View {
  let style: InterfaceStyle
  let clarity: ClarityChoice
  let tint: Color
  let dark: Bool

  var body: some View {
    HStack(spacing: 8) {
      circle("chevron.left")
      HStack(spacing: 6) {
        Image(systemName: "lock.fill").font(.system(size: 10))
        Text(verbatim: "ardia.dev").font(.system(size: 17))
        Spacer(minLength: 0)
        Image(systemName: "ellipsis").font(.system(size: 13))
      }
      .padding(.horizontal, 12)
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

  @ViewBuilder
  private func surface(_ shape: some Shape) -> some View {
    switch style {
    case .glass:
      Color.clear.glassEffect((clarity == .clear ? Glass.clear : Glass.regular).tint(tint.opacity(0.35)), in: shape)
    case .classic:
      shape.fill(dark ? Color(white: 0.17) : Color(white: 0.96))
    }
  }
}

struct AppIconPage: View {
  let services: any SettingsServices
  @Environment(\.settingsActions) private var actions
  @Environment(\.dynamicTypeSize) private var dynamicTypeSize
  @State private var minimal = false
  @State private var selected = "default"

  private static let icons = ["default", "midnight", "daylight", "plum", "ocean", "mono", "noir"]

  var body: some View {
    let columns = Typography.fontScale(for: dynamicTypeSize) >= LargeTextThreshold.appIconGridTwoPerRow ? 2 : 4
    Form {
      Section {
        Picker(String(localized: "Style"), selection: $minimal) {
          Text("Paint").tag(false)
          Text("Minimal").tag(true)
        }
        .pickerStyle(.segmented)
        .listRowBackground(Color.clear)
        .listRowInsets(EdgeInsets())
      }
      Section {
        LazyVGrid(columns: Array(repeating: GridItem(.flexible(), spacing: 12), count: columns), spacing: 12) {
          ForEach(Self.icons, id: \.self) { icon in
            let id = minimal ? icon + "-flat" : icon
            Button {
              selected = id
              actions.run(.setAppIcon(id == "default" ? nil : id))
            } label: {
              VStack(spacing: 6) {
                AppIconImage(side: 60)
                  .padding(3)
                  .overlay {
                    if selected == id {
                      RoundedRectangle(cornerRadius: 60 * 0.225 + 3, style: .continuous).strokeBorder(.blue, lineWidth: 2)
                    }
                  }
                Text(icon.capitalized)
                  .font(.footnote.weight(selected == id ? .semibold : .regular))
                  .minimumScaleFactor(0.7)
                  .lineLimit(1)
              }
            }
            .buttonStyle(.plain)
            .accessibilityAddTraits(selected == id ? .isSelected : [])
          }
        }
        .padding(.vertical, 8)
      }
    }
    .settingsChrome(SettingsPage.appIcon.title)
  }
}
#endif
