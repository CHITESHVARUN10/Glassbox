import GlassboxCore
import SwiftUI

/// Preferences window.
struct SettingsView: View {
    var body: some View {
        TabView {
            AppearanceSettings()
                .tabItem { Label("Appearance", systemImage: "paintpalette") }
            EditorSettings()
                .tabItem { Label("Editor", systemImage: "chevron.left.forwardslash.chevron.right") }
        }
        .frame(width: 560)
    }
}

private struct AppearanceSettings: View {
    @Environment(ThemeStore.self) private var themeStore

    var body: some View {
        @Bindable var themeStore = themeStore
        Form {
            Section("Theme") {
                LazyVGrid(columns: [GridItem(.adaptive(minimum: 150), spacing: 14)], spacing: 14) {
                    ForEach(Theme.all) { theme in
                        ThemeSwatch(theme: theme, isSelected: theme.id == themeStore.themeID)
                            .onTapGesture { themeStore.themeID = theme.id }
                    }
                }
                .padding(.vertical, 6)
            }
        }
        .formStyle(.grouped)
    }
}

private struct ThemeSwatch: View {
    let theme: Theme
    let isSelected: Bool

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            ZStack(alignment: .topLeading) {
                GlassBackdrop(theme: theme)
                VStack(alignment: .leading, spacing: 3) {
                    codeLine([(.keyword, "func "), (.function, "explain"), (.punctuation, "() {")])
                    codeLine([(.keyword, "  let "), (.variable, "x = "), (.string, "\"glass\"")])
                    codeLine([(.comment, "  // see inside")])
                    codeLine([(.punctuation, "}")])
                }
                .font(.system(size: 9, design: .monospaced))
                .padding(10)
            }
            .frame(height: 78)
            .clipShape(.rect(cornerRadius: 10))
            .overlay {
                RoundedRectangle(cornerRadius: 10)
                    .strokeBorder(isSelected ? theme.accent : .primary.opacity(0.1), lineWidth: isSelected ? 2 : 1)
            }
            HStack(spacing: 6) {
                Circle().fill(theme.accent).frame(width: 8, height: 8)
                Text(theme.name).font(.callout.weight(isSelected ? .semibold : .regular))
                if !theme.isDark {
                    Text("Light").font(.caption2).foregroundStyle(.secondary)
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
        return Text(line)
    }
}

private struct EditorSettings: View {
    @Environment(ThemeStore.self) private var themeStore

    var body: some View {
        @Bindable var themeStore = themeStore
        Form {
            Section("Text") {
                LabeledContent("Font size") {
                    Stepper(
                        "\(Int(themeStore.editorFontSize)) pt",
                        value: $themeStore.editorFontSize,
                        in: ThemeStore.fontSizeRange,
                        step: 1
                    )
                }
                Toggle("Show line numbers", isOn: $themeStore.showsLineNumbers)
            }
        }
        .formStyle(.grouped)
    }
}
