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
    var body: some View {
        ScrollView {
            AppearancePanel(columns: 3)
                .padding(20)
        }
        .frame(height: 420)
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
