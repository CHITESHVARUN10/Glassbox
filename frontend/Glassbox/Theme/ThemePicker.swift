import AppKit
import GlassboxCore
import SwiftUI
import UniformTypeIdentifiers

/// Toolbar button with a quick appearance panel: color scheme and theme families.
struct ThemeToolbarButton: View {
    @State private var isPresented = false

    var body: some View {
        Button {
            isPresented.toggle()
        } label: {
            Label("Appearance", systemImage: "paintpalette")
        }
        .help("Appearance and themes")
        .popover(isPresented: $isPresented, arrowEdge: .bottom) {
            QuickAppearancePanel()
                .padding(16)
                .frame(width: 360)
        }
    }
}

/// Compact version of the Appearance settings for the toolbar popover.
struct QuickAppearancePanel: View {
    @Environment(ThemeStore.self) private var themeStore

    var body: some View {
        @Bindable var themeStore = themeStore
        VStack(alignment: .leading, spacing: 14) {
            Picker("Color scheme", selection: $themeStore.mode) {
                ForEach(AppearanceMode.allCases) { mode in
                    Label(mode.title, systemImage: mode.symbolName).tag(mode)
                }
            }
            .pickerStyle(.segmented)
            .labelsHidden()

            LazyVGrid(columns: Array(repeating: GridItem(.flexible(), spacing: 8), count: 3), spacing: 8) {
                ForEach(themeStore.families) { family in
                    Button {
                        withAnimation(.easeInOut(duration: 0.25)) { themeStore.select(family) }
                    } label: {
                        VStack(spacing: 6) {
                            HStack(spacing: -6) {
                                ThemeOrb(theme: family.light, size: 26)
                                ThemeOrb(theme: family.dark, size: 26)
                            }
                            Text(family.name)
                                .font(.caption)
                                .lineLimit(1)
                        }
                        .frame(maxWidth: .infinity)
                        .padding(.vertical, 8)
                        .background(
                            themeStore.currentFamily?.id == family.id ? AnyShapeStyle(.tint.opacity(0.14)) : AnyShapeStyle(Color.primary.opacity(0.04)),
                            in: .rect(cornerRadius: 10)
                        )
                        .overlay {
                            if themeStore.currentFamily?.id == family.id {
                                RoundedRectangle(cornerRadius: 10).strokeBorder(.tint, lineWidth: 1.5)
                            }
                        }
                        .contentShape(.rect)
                    }
                    .buttonStyle(.plain)
                }
            }

            SettingsLink {
                Label("More in Settings…", systemImage: "gearshape")
                    .font(.callout)
            }
            .buttonStyle(.borderless)
        }
    }
}

// MARK: - Orbs

/// A glassy sphere in a theme's colors.
struct ThemeOrb: View {
    let theme: Theme
    var size: CGFloat = 46

    var body: some View {
        ZStack {
            Circle()
                .fill(LinearGradient(colors: [theme.backgroundTop, theme.backgroundBottom], startPoint: .top, endPoint: .bottom))
            Circle()
                .fill(RadialGradient(
                    colors: [theme.accent, theme.accent.opacity(0)],
                    center: UnitPoint(x: 0.72, y: 0.3), startRadius: 0, endRadius: size * 0.62
                ))
            Circle()
                .fill(RadialGradient(
                    colors: [theme.glowSecondary.opacity(1), .clear],
                    center: UnitPoint(x: 0.25, y: 0.85), startRadius: 0, endRadius: size * 0.6
                ))
            Circle()
                .fill(RadialGradient(
                    colors: [.white.opacity(theme.isDark ? 0.28 : 0.85), .clear],
                    center: UnitPoint(x: 0.32, y: 0.26), startRadius: 0, endRadius: size * 0.36
                ))
        }
        .frame(width: size, height: size)
        .overlay(Circle().strokeBorder(.white.opacity(theme.isDark ? 0.1 : 0.5), lineWidth: 0.5))
        .shadow(color: .black.opacity(0.25), radius: 3, y: 1.5)
    }
}

/// An orb you can pick, with a ring and a sun/moon badge when it's the chosen light/dark theme.
struct SelectableOrb: View {
    let theme: Theme
    let isSelected: Bool
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            ThemeOrb(theme: theme, size: 46)
                .padding(5)
                .overlay {
                    if isSelected {
                        Circle().strokeBorder(.tint, lineWidth: 2.5)
                    }
                }
                .overlay(alignment: .bottomTrailing) {
                    if isSelected {
                        Image(systemName: theme.isDark ? "moon.fill" : "sun.max.fill")
                            .font(.system(size: 9, weight: .bold))
                            .foregroundStyle(.white)
                            .frame(width: 18, height: 18)
                            .background(Color.black.opacity(0.85), in: .circle)
                            .overlay(Circle().strokeBorder(.white.opacity(0.25)))
                    }
                }
                .contentShape(.circle)
        }
        .buttonStyle(.plain)
        .help("Use \(theme.name) in \(theme.isDark ? "dark" : "light") mode")
    }
}

// MARK: - Color scheme previews

/// A tiny window in a theme: sidebar, title, text lines, a card and the composer.
struct MiniWindow: View {
    let theme: Theme

    var body: some View {
        let ink = theme.isDark ? Color.white : Color.black
        GeometryReader { proxy in
            let w = proxy.size.width
            let h = proxy.size.height
            ZStack(alignment: .topLeading) {
                LinearGradient(colors: [theme.backgroundTop, theme.backgroundBottom], startPoint: .top, endPoint: .bottom)
                Circle().fill(theme.glowPrimary).frame(width: w * 0.5).blur(radius: 20).offset(x: -w * 0.1, y: -h * 0.3)
                // Sidebar
                VStack(alignment: .leading, spacing: 5) {
                    Capsule().fill(ink.opacity(0.14)).frame(width: w * 0.16, height: 6)
                    ForEach(0..<3, id: \.self) { _ in
                        Capsule().fill(ink.opacity(0.07)).frame(width: w * 0.16, height: 6)
                    }
                }
                .padding(8)
                .frame(width: w * 0.22, height: h, alignment: .topLeading)
                .background(ink.opacity(0.04))
                // Content
                VStack(alignment: .leading, spacing: 5) {
                    Capsule().fill(theme.accent.opacity(0.35)).frame(width: w * 0.22, height: 7)
                        .frame(maxWidth: .infinity, alignment: .trailing)
                    Capsule().fill(ink.opacity(0.13)).frame(width: w * 0.32, height: 5)
                    Capsule().fill(ink.opacity(0.1)).frame(width: w * 0.24, height: 5)
                    Spacer(minLength: 0)
                    HStack {
                        Capsule().fill(ink.opacity(0.1)).frame(width: w * 0.2, height: 4)
                        Spacer()
                        Circle().fill(theme.accent).frame(width: 9, height: 9)
                    }
                    .padding(.horizontal, 6)
                    .frame(height: 16)
                    .background(ink.opacity(0.05), in: .capsule)
                    .overlay(Capsule().strokeBorder(ink.opacity(0.1)))
                }
                .padding(8)
                .padding(.leading, w * 0.22)
                // Card
                VStack(alignment: .leading, spacing: 5) {
                    ForEach([Color.green, .blue, .yellow], id: \.self) { dot in
                        HStack(spacing: 3) {
                            Circle().fill(dot.opacity(0.8)).frame(width: 3, height: 3)
                            Capsule().fill(ink.opacity(0.15)).frame(width: w * 0.1, height: 3)
                        }
                    }
                }
                .padding(6)
                .background(Color(nsColor: theme.editorBackground), in: .rect(cornerRadius: 5))
                .overlay(RoundedRectangle(cornerRadius: 5).strokeBorder(ink.opacity(0.1)))
                .offset(x: w * 0.7, y: h * 0.12)
            }
        }
        .clipped()
    }
}

struct ColorSchemeCard: View {
    let mode: AppearanceMode
    let isSelected: Bool
    let light: Theme
    let dark: Theme
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            VStack(spacing: 8) {
                Group {
                    switch mode {
                    case .light: MiniWindow(theme: light)
                    case .dark: MiniWindow(theme: dark)
                    case .system:
                        ZStack {
                            MiniWindow(theme: light)
                            MiniWindow(theme: dark)
                                .mask(alignment: .trailing) {
                                    GeometryReader { proxy in
                                        Rectangle().frame(width: proxy.size.width / 2).offset(x: proxy.size.width / 2)
                                    }
                                }
                        }
                    }
                }
                .frame(height: 92)
                .clipShape(.rect(cornerRadius: 9))
                Text(mode.title)
                    .font(.callout.weight(isSelected ? .semibold : .regular))
                    .foregroundStyle(isSelected ? .primary : .secondary)
            }
            .padding(7)
            .background(Color.primary.opacity(0.035), in: .rect(cornerRadius: 14))
            .overlay(
                RoundedRectangle(cornerRadius: 14)
                    .strokeBorder(isSelected ? AnyShapeStyle(.tint) : AnyShapeStyle(Color.primary.opacity(0.1)), lineWidth: isSelected ? 2 : 1)
            )
            .contentShape(.rect)
        }
        .buttonStyle(.plain)
    }
}

// MARK: - Theme cards

struct ThemeFamilyCard: View {
    let family: ThemeFamily
    var onDuplicate: () -> Void
    var onExport: () -> Void
    var onDelete: () -> Void
    @Environment(ThemeStore.self) private var themeStore
    @State private var isHovered = false

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack(spacing: 14) {
                SelectableOrb(theme: family.light, isSelected: themeStore.isSelected(family.light)) {
                    withAnimation(.easeInOut(duration: 0.25)) { themeStore.select(family.light) }
                }
                SelectableOrb(theme: family.dark, isSelected: themeStore.isSelected(family.dark)) {
                    withAnimation(.easeInOut(duration: 0.25)) { themeStore.select(family.dark) }
                }
            }
            .frame(maxWidth: .infinity)
            HStack {
                Text(family.name)
                    .font(.body.weight(.medium))
                    .lineLimit(1)
                if family.isCustom {
                    Text("Custom")
                        .font(.caption2.weight(.medium))
                        .foregroundStyle(.secondary)
                        .padding(.horizontal, 5)
                        .padding(.vertical, 1)
                        .background(.primary.opacity(0.07), in: .capsule)
                }
                Spacer()
                Button(action: onDuplicate) {
                    Image(systemName: "plus.square.on.square")
                }
                .buttonStyle(.borderless)
                .foregroundStyle(.secondary)
                .help("Create a theme from \(family.name)")
            }
        }
        .padding(14)
        .background(Color.primary.opacity(isHovered ? 0.05 : 0.03), in: .rect(cornerRadius: 14))
        .overlay(RoundedRectangle(cornerRadius: 14).strokeBorder(Color.primary.opacity(0.09)))
        .onHover { isHovered = $0 }
        .contextMenu {
            Button("Use for Light and Dark") { themeStore.select(family) }
            Button("Create Theme from \(family.name)…", action: onDuplicate)
            if family.isCustom {
                Divider()
                Button("Export…", action: onExport)
                Button("Delete", role: .destructive, action: onDelete)
            }
        }
    }
}

// MARK: - Theme editor

/// Create (or start from) a theme: a base family plus your own accents for light and dark.
struct ThemeEditorSheet: View {
    @State var spec: CustomThemeSpec
    let onSave: (CustomThemeSpec) -> Void
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        let family = spec.family
        VStack(alignment: .leading, spacing: 18) {
            Text("Create Theme")
                .font(.title2.weight(.semibold))
            HStack(spacing: 12) {
                MiniWindow(theme: family.light)
                    .frame(height: 110)
                    .clipShape(.rect(cornerRadius: 10))
                MiniWindow(theme: family.dark)
                    .frame(height: 110)
                    .clipShape(.rect(cornerRadius: 10))
            }
            Form {
                TextField("Name", text: $spec.name)
                Picker("Start from", selection: $spec.base) {
                    ForEach(ThemeFamily.builtIn) { base in
                        Text(base.name).tag(base.id)
                    }
                }
                ColorPicker("Light accent", selection: color(\.lightAccent), supportsOpacity: false)
                ColorPicker("Dark accent", selection: color(\.darkAccent), supportsOpacity: false)
            }
            .formStyle(.grouped)
            .scrollDisabled(true)
            HStack {
                Spacer()
                Button("Cancel", role: .cancel) { dismiss() }
                    .keyboardShortcut(.cancelAction)
                Button("Create") {
                    onSave(spec)
                    dismiss()
                }
                .keyboardShortcut(.defaultAction)
                .disabled(spec.name.trimmingCharacters(in: .whitespaces).isEmpty)
            }
        }
        .padding(22)
        .frame(width: 480)
    }

    private func color(_ keyPath: WritableKeyPath<CustomThemeSpec, String>) -> Binding<Color> {
        Binding(
            get: { Color(nsColor: NSColor(hexString: spec[keyPath: keyPath]) ?? .systemBlue) },
            set: { spec[keyPath: keyPath] = NSColor($0).hexString }
        )
    }

    /// A new theme based on `family`, with its accents. Custom families pass their own base.
    static func spec(from family: ThemeFamily, base: String? = nil) -> CustomThemeSpec {
        CustomThemeSpec(
            id: UUID().uuidString,
            name: family.isCustom ? "\(family.name) Copy" : "My \(family.name)",
            base: base ?? family.id,
            darkAccent: NSColor(family.dark.accent).hexString,
            lightAccent: NSColor(family.light.accent).hexString
        )
    }
}

/// Import and export of custom themes as JSON files.
enum ThemeFiles {
    static func importTheme(into store: ThemeStore) {
        let panel = NSOpenPanel()
        panel.allowedContentTypes = [.json]
        panel.message = "Choose a Glassbox theme (.json)"
        guard panel.runModal() == .OK, let url = panel.url else { return }
        do {
            let spec = try JSONDecoder().decode(CustomThemeSpec.self, from: Data(contentsOf: url))
            store.addCustomTheme(spec)
        } catch {
            let alert = NSAlert()
            alert.messageText = "This file isn't a Glassbox theme"
            alert.informativeText = error.localizedDescription
            alert.runModal()
        }
    }

    static func export(_ spec: CustomThemeSpec) {
        let panel = NSSavePanel()
        panel.allowedContentTypes = [.json]
        panel.nameFieldStringValue = "\(spec.name).json"
        guard panel.runModal() == .OK, let url = panel.url else { return }
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.prettyPrinted, .sortedKeys]
        try? encoder.encode(spec).write(to: url)
    }
}
