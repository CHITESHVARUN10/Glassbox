import AppKit
import GlassboxCore
import SwiftUI

/// Preferences: one scrolling Appearance page (color scheme, themes, interface, typography).
struct SettingsView: View {
    @Environment(ThemeStore.self) private var themeStore

    var body: some View {
        ScrollViewReader { reader in
            ScrollView {
                VStack(alignment: .leading, spacing: 34) {
                    ColorSchemeSection().id("scheme")
                    ThemesSection().id("themes")
                    InterfaceSection().id("interface")
                    TypographySection().id("typography")
                }
                .padding(.horizontal, 30)
                .padding(.vertical, 26)
                .frame(maxWidth: 820)
                .frame(maxWidth: .infinity)
            }
            .task {
                // Development: `--settings-section typography` scrolls there (for screenshots).
                let arguments = ProcessInfo.processInfo.arguments
                if let index = arguments.firstIndex(of: "--settings-section"), arguments.indices.contains(index + 1) {
                    try? await Task.sleep(for: .milliseconds(300))
                    reader.scrollTo(arguments[index + 1], anchor: .top)
                }
            }
        }
        .frame(minWidth: 640, idealWidth: 780, minHeight: 520, idealHeight: 820)
        .navigationTitle("Appearance")
        .tint(themeStore.theme.accent)
        .preferredColorScheme(themeStore.isDark ? .dark : .light)
    }
}

// MARK: - Building blocks

private struct SettingsSection<Content: View, Accessory: View>: View {
    let title: String
    @ViewBuilder var accessory: Accessory
    @ViewBuilder var content: Content

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack {
                Text(title)
                    .font(.title3.weight(.semibold))
                Spacer()
                accessory
            }
            content
        }
    }
}

extension SettingsSection where Accessory == EmptyView {
    init(title: String, @ViewBuilder content: () -> Content) {
        self.title = title
        accessory = EmptyView()
        self.content = content()
    }
}

/// Rows in a rounded card, separated by hairlines.
private struct SettingsCard<Content: View>: View {
    @ViewBuilder var content: Content

    var body: some View {
        VStack(spacing: 0) {
            Group(subviews: content) { rows in
                ForEach(Array(rows.enumerated()), id: \.offset) { index, row in
                    if index > 0 { Divider().opacity(0.6) }
                    row
                }
            }
        }
        .background(Color.primary.opacity(0.035), in: .rect(cornerRadius: 16))
        .overlay(RoundedRectangle(cornerRadius: 16).strokeBorder(Color.primary.opacity(0.08)))
    }
}

private struct SettingsRow<Control: View>: View {
    let title: String
    let detail: String
    @ViewBuilder var control: Control

    var body: some View {
        HStack(alignment: .center, spacing: 20) {
            VStack(alignment: .leading, spacing: 3) {
                Text(title)
                    .font(.body.weight(.medium))
                Text(detail)
                    .font(.callout)
                    .foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
            }
            Spacer(minLength: 12)
            control
        }
        .padding(.horizontal, 18)
        .padding(.vertical, 14)
    }
}

/// "100%" + slider, like T3.
private struct PercentSlider: View {
    @Binding var value: Double
    let range: ClosedRange<Double>

    var body: some View {
        HStack(spacing: 12) {
            Text("\(Int((value * 100).rounded()))%")
                .font(.callout.monospacedDigit())
                .frame(width: 48)
                .padding(.vertical, 4)
                .background(.primary.opacity(0.06), in: .rect(cornerRadius: 6))
            Slider(value: $value, in: range)
                .frame(width: 200)
        }
    }
}

// MARK: - Color scheme

private struct ColorSchemeSection: View {
    @Environment(ThemeStore.self) private var themeStore

    var body: some View {
        SettingsSection(title: "Color scheme") {
            HStack(spacing: 14) {
                ForEach(AppearanceMode.allCases) { mode in
                    ColorSchemeCard(
                        mode: mode,
                        isSelected: themeStore.mode == mode,
                        light: themeStore.lightTheme,
                        dark: themeStore.darkTheme
                    ) {
                        withAnimation(.easeInOut(duration: 0.25)) { themeStore.mode = mode }
                    }
                }
            }
        }
    }
}

// MARK: - Themes

private struct ThemesSection: View {
    @Environment(ThemeStore.self) private var themeStore
    @State private var draft: CustomThemeSpec?

    var body: some View {
        SettingsSection(title: "Themes") {
            HStack(spacing: 8) {
                Button {
                    draft = ThemeEditorSheet.spec(from: themeStore.currentFamily ?? ThemeFamily.builtIn[0])
                } label: {
                    Label("Create theme", systemImage: "paintbrush.pointed")
                }
                Button {
                    ThemeFiles.importTheme(into: themeStore)
                } label: {
                    Label("Add theme", systemImage: "plus")
                }
                .help("Import a theme from a .json file")
            }
            .buttonStyle(.bordered)
            .controlSize(.regular)
        } content: {
            VStack(alignment: .leading, spacing: 10) {
                LazyVGrid(columns: Array(repeating: GridItem(.flexible(), spacing: 12), count: 3), spacing: 12) {
                    ForEach(themeStore.families) { family in
                        ThemeFamilyCard(
                            family: family,
                            onDuplicate: { draft = spec(from: family) },
                            onExport: { customSpec(for: family).map(ThemeFiles.export) },
                            onDelete: { customSpec(for: family).map { themeStore.deleteCustomTheme(id: $0.id) } }
                        )
                    }
                }
                Text("Pick a light and a dark variant. \(themeStore.mode == .system ? "System switches between them with your Mac." : "The color scheme above decides which one shows.")")
                    .font(.callout)
                    .foregroundStyle(.secondary)
            }
        }
        .sheet(item: $draft) { spec in
            ThemeEditorSheet(spec: spec) { themeStore.addCustomTheme($0) }
        }
    }

    private func customSpec(for family: ThemeFamily) -> CustomThemeSpec? {
        themeStore.customThemes.first { "custom-\($0.id)" == family.id }
    }

    private func spec(from family: ThemeFamily) -> CustomThemeSpec {
        ThemeEditorSheet.spec(from: family, base: customSpec(for: family)?.base)
    }
}

// MARK: - Interface

private struct InterfaceSection: View {
    @Environment(ThemeStore.self) private var themeStore
    @State private var showsAdvanced = false

    var body: some View {
        @Bindable var themeStore = themeStore
        SettingsSection(title: "Interface") {
            SettingsCard {
                SettingsRow(title: "Contrast", detail: "Adjust the contrast of text, code and surfaces across the interface.") {
                    PercentSlider(value: $themeStore.contrast, range: ThemeStore.contrastRange)
                }
                SettingsRow(title: "Glass tint", detail: "Higher values make the composer and panels more solid.") {
                    PercentSlider(value: $themeStore.glassTint, range: 0...1)
                }
                SettingsRow(title: "Effort display", detail: "Show reasoning effort in the composer as its name, such as High, or as bars.") {
                    HStack(spacing: 10) {
                        if let sample = themeStore.effortDisplay == .bars ? "high" : nil {
                            EffortBars(effort: sample, levels: ["low", "medium", "high", "xhigh"])
                        }
                        Picker("Effort display", selection: $themeStore.effortDisplay) {
                            ForEach(EffortDisplay.allCases) { Text($0.title).tag($0) }
                        }
                        .labelsHidden()
                        .fixedSize()
                    }
                }
                SettingsRow(title: "Animate diagrams", detail: "Draw diagrams in when they appear, and send a pulse along each step as a flow plays.") {
                    Toggle("Animate diagrams", isOn: $themeStore.animatesDiagrams)
                        .labelsHidden()
                        .toggleStyle(.switch)
                }
                VStack(alignment: .leading, spacing: 10) {
                    DisclosureGroup("Advanced", isExpanded: $showsAdvanced) {
                        HStack {
                            Text("Put contrast, glass tint, effort display and animation back to their defaults.")
                                .font(.callout)
                                .foregroundStyle(.secondary)
                            Spacer()
                            Button("Reset") { withAnimation { themeStore.resetInterface() } }
                        }
                        .padding(.top, 8)
                    }
                }
                .padding(.horizontal, 18)
                .padding(.vertical, 12)
            }
        }
    }
}

// MARK: - Typography

private struct TypographySection: View {
    @Environment(ThemeStore.self) private var themeStore

    var body: some View {
        @Bindable var themeStore = themeStore
        SettingsSection(title: "Typography") {
            SettingsCard {
                VStack(alignment: .leading, spacing: 12) {
                    SettingsRow(title: "Chat font", detail: "Answers and messages in the assistant.") {
                        HStack(spacing: 8) {
                            Picker("Chat font", selection: $themeStore.chatFont) {
                                ForEach(ChatFont.allCases) { Text($0.title).tag($0) }
                            }
                            .labelsHidden()
                            .frame(width: 160)
                            sizePicker($themeStore.chatFontSize, range: ThemeStore.chatFontSizeRange, steps: [11, 12, 13, 13.5, 14, 15, 16, 17, 18, 20])
                        }
                    }
                    MarkdownText(text: "Ask how **login** works: Glassbox draws the flow, plays it step by step and links each box to `src/auth.rs:42`.")
                        .padding(14)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .background(Color.primary.opacity(0.04), in: .rect(cornerRadius: 12))
                        .overlay(RoundedRectangle(cornerRadius: 12).strokeBorder(Color.primary.opacity(0.08)))
                        .padding(.horizontal, 18)
                        .padding(.bottom, 16)
                        .allowsHitTesting(false)
                }
                VStack(alignment: .leading, spacing: 12) {
                    SettingsRow(title: "Code font", detail: "The editor, code blocks, diffs and tool output.") {
                        HStack(spacing: 8) {
                            Picker("Code font", selection: $themeStore.codeFontName) {
                                Text("SF Mono").tag("")
                                Divider()
                                ForEach(MonospacedFonts.families, id: \.self) { Text($0).tag($0) }
                            }
                            .labelsHidden()
                            .frame(width: 160)
                            sizePicker($themeStore.editorFontSize, range: ThemeStore.fontSizeRange, steps: Array(stride(from: 10.0, through: 24, by: 1)))
                        }
                    }
                    CodeFontPreview()
                        .padding(.horizontal, 18)
                        .padding(.bottom, 16)
                }
                SettingsRow(title: "Word wrap", detail: "Wrap long lines in the editor instead of scrolling sideways.") {
                    Toggle("Word wrap", isOn: $themeStore.wrapsLines)
                        .labelsHidden()
                        .toggleStyle(.switch)
                }
                SettingsRow(title: "Line numbers", detail: "Show line numbers in the editor gutter.") {
                    Toggle("Line numbers", isOn: $themeStore.showsLineNumbers)
                        .labelsHidden()
                        .toggleStyle(.switch)
                }
            }
        }
    }

    private func sizePicker(_ value: Binding<Double>, range: ClosedRange<Double>, steps: [Double]) -> some View {
        Picker("Size", selection: value) {
            ForEach(steps.filter(range.contains), id: \.self) { size in
                Text(size == size.rounded() ? "\(Int(size)) pt" : String(format: "%.1f pt", size)).tag(size)
            }
        }
        .labelsHidden()
        .frame(width: 90)
    }
}

/// Monospaced font families installed on this Mac.
enum MonospacedFonts {
    static let families: [String] = {
        let manager = NSFontManager.shared
        let excluded: Set<String> = ["SF Mono"]
        return manager.availableFontFamilies.filter { family in
            guard !excluded.contains(family), !family.hasPrefix("."),
                  let font = manager.font(withFamily: family, traits: [], weight: 5, size: 12) else { return false }
            return font.isFixedPitch
        }
    }()
}

/// A small diff and a terminal, in the chosen code font and theme.
private struct CodeFontPreview: View {
    @Environment(ThemeStore.self) private var themeStore

    private let removed = "  return user.name.toUpperCase();"
    private let added = "  return `${user.name} <${user.email}>`; // 0O 1lI"

    var body: some View {
        let theme = themeStore.theme
        let font = Font(themeStore.codeFont(size: themeStore.editorFontSize))
        let highlighter = GlassboxCodeHighlighter(theme: theme)
        VStack(spacing: 10) {
            VStack(alignment: .leading, spacing: 0) {
                HStack {
                    Image(systemName: "doc.text")
                        .foregroundStyle(.tint)
                    Text("src/formatUser.ts")
                    Spacer()
                    Text("−1").foregroundStyle(.red)
                    Text("+1").foregroundStyle(.green)
                }
                .font(.callout)
                .padding(.horizontal, 12)
                .padding(.vertical, 8)
                diffLine("1", " ", highlighter.highlightCode("export function formatUser(user: User) {", language: "ts"), nil)
                diffLine("2", "−", highlighter.highlightCode(removed, language: "ts"), .red)
                diffLine("2", "+", highlighter.highlightCode(added, language: "ts"), .green)
                diffLine("3", " ", highlighter.highlightCode("}", language: "ts"), nil)
                    .padding(.bottom, 6)
            }
            .font(font)
            .background(Color(nsColor: theme.editorBackground), in: .rect(cornerRadius: 10))
            .overlay(RoundedRectangle(cornerRadius: 10).strokeBorder(Color.primary.opacity(0.08)))

            VStack(alignment: .leading, spacing: 4) {
                terminal([("➜ ", .green), ("glassbox ", .cyan), ("git:(", .blue), ("master", .red), (") ", .blue), ("cargo test", .white)])
                terminal([("   Compiling ", .green), ("glassbox-core v0.1.0", .white)])
                terminal([("running 31 tests", .white)])
                terminal([("test result: ", .white), ("ok", .green), (". 31 passed; 0 failed", .white)])
            }
            .font(font)
            .padding(12)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(Color.black.opacity(0.88), in: .rect(cornerRadius: 10))
            .overlay(RoundedRectangle(cornerRadius: 10).strokeBorder(Color.primary.opacity(0.08)))
        }
        .allowsHitTesting(false)
    }

    private func diffLine(_ number: String, _ mark: String, _ code: Text, _ tint: Color?) -> some View {
        HStack(spacing: 0) {
            Rectangle().fill(tint ?? .clear).frame(width: 3)
            Text(number)
                .foregroundStyle(Color(nsColor: themeStore.theme.gutterText))
                .frame(width: 34, alignment: .trailing)
            Text(mark)
                .foregroundStyle(tint ?? .clear)
                .frame(width: 22)
            code
                .lineLimit(1)
            Spacer(minLength: 0)
        }
        .padding(.vertical, 2)
        .background((tint ?? .clear).opacity(0.13))
    }

    private func terminal(_ parts: [(String, Color)]) -> some View {
        parts.reduce(Text("")) { line, part in
            Text("\(line)\(Text(part.0).foregroundStyle(part.1))")
        }
        .lineLimit(1)
    }
}
