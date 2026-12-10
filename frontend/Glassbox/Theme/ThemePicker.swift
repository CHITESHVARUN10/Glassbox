import GlassboxCore
import SwiftUI

/// Toolbar button that opens a small appearance panel: Auto / Dark / Light, and theme swatches.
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
            AppearancePanel(columns: 2)
                .padding(16)
                .frame(width: 340)
        }
    }
}

/// Appearance mode + dark and light theme swatches. Used in the toolbar popover and Settings.
struct AppearancePanel: View {
    @Environment(ThemeStore.self) private var themeStore
    var columns = 3

    var body: some View {
        @Bindable var themeStore = themeStore
        VStack(alignment: .leading, spacing: 14) {
            Picker("Appearance", selection: $themeStore.mode) {
                ForEach(AppearanceMode.allCases) { mode in
                    Label(mode.title, systemImage: mode.symbolName).tag(mode)
                }
            }
            .pickerStyle(.segmented)
            .labelsHidden()

            themeGrid("Dark", themes: Theme.dark, selectedID: themeStore.darkThemeID)
            themeGrid("Light", themes: Theme.light, selectedID: themeStore.lightThemeID)

            if themeStore.mode == .system {
                Text("Auto follows your Mac: \(themeStore.darkTheme.name) in dark mode, \(themeStore.lightTheme.name) in light mode.")
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
            }
        }
    }

    private func themeGrid(_ title: String, themes: [Theme], selectedID: String) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            Text(title)
                .font(.subheadline.weight(.semibold))
                .foregroundStyle(.secondary)
            LazyVGrid(columns: Array(repeating: GridItem(.flexible(), spacing: 10), count: columns), spacing: 10) {
                ForEach(themes) { theme in
                    Button {
                        withAnimation(.easeInOut(duration: 0.25)) { themeStore.select(theme) }
                    } label: {
                        ThemeSwatch(
                            theme: theme,
                            isSelected: theme.id == selectedID,
                            isActive: theme.id == themeStore.theme.id
                        )
                    }
                    .buttonStyle(.plain)
                }
            }
        }
    }
}

/// A miniature of the theme: backdrop, glass pane and a few highlighted lines.
struct ThemeSwatch: View {
    let theme: Theme
    let isSelected: Bool
    var isActive = false

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            ZStack(alignment: .topLeading) {
                GlassBackdrop(theme: theme)
                VStack(alignment: .leading, spacing: 3) {
                    codeLine([(.keyword, "func "), (.function, "explain"), (.punctuation, "() {")])
                    codeLine([(.keyword, "  let "), (.variable, "box = "), (.string, "\"glass\"")])
                    codeLine([(.comment, "  // see inside")])
                    codeLine([(.punctuation, "}")])
                }
                .font(.system(size: 8.5, design: .monospaced))
                .padding(8)
                .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
                .background(Color(nsColor: theme.editorBackground), in: .rect(cornerRadius: 6))
                .padding(8)
            }
            .frame(height: 74)
            .clipShape(.rect(cornerRadius: 10))
            .overlay {
                RoundedRectangle(cornerRadius: 10)
                    .strokeBorder(isSelected ? theme.accent : .primary.opacity(0.12), lineWidth: isSelected ? 2 : 1)
            }
            HStack(spacing: 5) {
                Circle().fill(theme.accent).frame(width: 7, height: 7)
                Text(theme.name)
                    .font(.caption.weight(isSelected ? .semibold : .regular))
                if isActive {
                    Image(systemName: "checkmark")
                        .font(.system(size: 8, weight: .bold))
                        .foregroundStyle(.secondary)
                        .help("In use now")
                }
            }
        }
        .contentShape(.rect)
    }

    private func codeLine(_ parts: [(kind: HighlightKind, text: String)]) -> some View {
        var line = AttributedString()
        for part in parts {
            var run = AttributedString(part.text)
            run.foregroundColor = Color(nsColor: theme.color(for: part.kind))
            line += run
        }
        return Text(line).lineLimit(1)
    }
}
