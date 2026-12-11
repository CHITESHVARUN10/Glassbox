import GlassboxCore
import SwiftUI

/// "✳ Opus 5.5 High" in the composer. Opens a panel with agents on a rail, a searchable model
/// list (⌘1…⌘9, arrows + Return) and the reasoning level for the current model.
struct ModelPicker: View {
    let model: AssistantModel
    @Environment(ThemeStore.self) private var themeStore
    @State private var isPresented = false

    var body: some View {
        Button {
            isPresented.toggle()
        } label: {
            HStack(spacing: 5) {
                Image(systemName: model.activeProvider.symbolName)
                    .foregroundStyle(model.activeProvider.tint)
                    .fontWeight(.semibold)
                Text(model.activeModel?.shortName ?? model.activeModelID ?? model.activeProvider.displayName)
                    .foregroundStyle(.primary)
                if let effort = model.activeEffort {
                    if themeStore.effortDisplay == .bars {
                        EffortBars(effort: effort, levels: model.activeModel?.efforts ?? [])
                    } else {
                        Text(ReasoningEffort.title(effort))
                            .foregroundStyle(.secondary)
                    }
                }
            }
            .lineLimit(1)
            .padding(.horizontal, 8)
            .padding(.vertical, 5)
            .background(isPresented ? AnyShapeStyle(.primary.opacity(0.08)) : AnyShapeStyle(.clear), in: .capsule)
            .contentShape(.capsule)
        }
        .buttonStyle(.plain)
        .help("Model and reasoning")
        .popover(isPresented: $isPresented, arrowEdge: .top) {
            ModelPickerPanel(model: model) { isPresented = false }
        }
        .task {
            // Development: `--open-model-picker` shows the panel at launch (for screenshots).
            if ProcessInfo.processInfo.arguments.contains("--open-model-picker") {
                try? await Task.sleep(for: .seconds(2))
                isPresented = true
            }
        }
    }
}

// MARK: - Panel

private enum RailItem: Hashable {
    case favorites
    case provider(AgentProvider)
}

/// One selectable row: a model, or an agent's default when it lists none.
private struct ModelEntry: Identifiable, Hashable {
    let provider: AgentProvider
    let info: ModelInfo?

    var id: String { "\(provider.storageKey)|\(info?.id ?? "")" }
    var name: String { info?.displayName ?? "Default model" }
}

private struct ModelPickerPanel: View {
    let model: AssistantModel
    let dismiss: () -> Void

    @State private var rail: RailItem
    @State private var query = ""
    @State private var highlighted = 0
    @State private var showsOlder = false
    @FocusState private var isSearchFocused: Bool
    @AppStorage("assistant.favoriteModels") private var favoritesRaw = ""

    private var center: AgentCenter { model.center }

    init(model: AssistantModel, dismiss: @escaping () -> Void) {
        self.model = model
        self.dismiss = dismiss
        _rail = State(initialValue: .provider(model.activeProvider))
    }

    var body: some View {
        VStack(spacing: 0) {
            HStack(spacing: 0) {
                railView
                Divider()
                listColumn
                    .frame(width: 300)
                Divider()
                ReasoningColumn(model: model)
                    .frame(width: 190)
            }
            Divider()
            footer
        }
        .frame(height: 380)
        .background(shortcuts)
        .task { await center.loadModels() }
        .onAppear {
            isSearchFocused = true
            highlighted = visibleEntries.firstIndex(where: isCurrent) ?? 0
        }
        .onChange(of: query) { highlighted = 0 }
        .onChange(of: rail) { highlighted = 0; showsOlder = false }
    }

    // MARK: Rail

    private var railView: some View {
        VStack(spacing: 6) {
            railButton(.favorites, help: "Favorites") {
                Image(systemName: "star.fill").foregroundStyle(.yellow)
            }
            Divider().frame(width: 24).padding(.vertical, 2)
            ForEach(AgentProvider.allCases) { provider in
                let status = center.status(of: provider)
                railButton(.provider(provider), help: railHelp(provider, status)) {
                    Image(systemName: provider.symbolName)
                        .fontWeight(.semibold)
                        .foregroundStyle(provider.tint)
                        .opacity(status?.ready == false ? 0.4 : 1)
                }
            }
            Spacer()
        }
        .font(.system(size: 15))
        .padding(.vertical, 10)
        .frame(width: 52)
    }

    private func railButton<Icon: View>(_ item: RailItem, help: String, @ViewBuilder icon: () -> Icon) -> some View {
        let selected = query.isEmpty && rail == item
        return Button {
            query = ""
            rail = item
        } label: {
            icon()
                .frame(width: 34, height: 34)
                .background(selected ? AnyShapeStyle(.primary.opacity(0.10)) : AnyShapeStyle(.clear), in: .rect(cornerRadius: 9))
                .overlay(alignment: .leading) {
                    if selected {
                        Capsule().fill(.tint).frame(width: 3, height: 16).offset(x: -8)
                    }
                }
                .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .help(help)
    }

    private func railHelp(_ provider: AgentProvider, _ status: ProviderStatus?) -> String {
        guard let status else { return provider.displayName }
        return status.ready ? provider.displayName : "\(provider.displayName): \(status.note ?? "not available")"
    }

    // MARK: List

    private var listColumn: some View {
        VStack(spacing: 0) {
            HStack(spacing: 7) {
                Image(systemName: "magnifyingglass").foregroundStyle(.secondary)
                TextField("Search models", text: $query)
                    .textFieldStyle(.plain)
                    .focused($isSearchFocused)
                    .onKeyPress(.downArrow) { move(1); return .handled }
                    .onKeyPress(.upArrow) { move(-1); return .handled }
                    .onSubmit { choose(at: highlighted) }
            }
            .padding(.horizontal, 12)
            .padding(.vertical, 10)
            Divider().padding(.horizontal, 10)

            ScrollViewReader { proxy in
                ScrollView {
                    VStack(alignment: .leading, spacing: 2) {
                        listContent
                    }
                    .padding(6)
                }
                .onChange(of: highlighted) { proxy.scrollTo(highlighted) }
            }
        }
    }

    @ViewBuilder
    private var listContent: some View {
        let entries = visibleEntries
        if let message = emptyMessage(entries) {
            Text(message)
                .font(.callout)
                .foregroundStyle(.secondary)
                .fixedSize(horizontal: false, vertical: true)
                .textSelection(.enabled)
                .padding(10)
        }
        ForEach(Array(entries.enumerated()), id: \.element.id) { index, entry in
            row(entry, index: index)
                .id(index)
        }
        if query.isEmpty, case .provider(let provider) = rail {
            let older = olderModels(provider)
            if !older.isEmpty {
                Button {
                    withAnimation(.snappy) { showsOlder.toggle() }
                } label: {
                    HStack(spacing: 6) {
                        Image(systemName: "chevron.right")
                            .font(.system(size: 9, weight: .bold))
                            .rotationEffect(.degrees(showsOlder ? 90 : 0))
                        Text("Older models")
                        Text("\(older.count)").foregroundStyle(.tertiary)
                    }
                    .font(.callout)
                    .foregroundStyle(.secondary)
                    .padding(.horizontal, 8)
                    .padding(.vertical, 6)
                    .contentShape(.rect)
                }
                .buttonStyle(.plain)
            }
        }
    }

    private func row(_ entry: ModelEntry, index: Int) -> some View {
        ModelRow(
            entry: entry,
            isCurrent: isCurrent(entry),
            isHighlighted: index == highlighted,
            isFavorite: favorites.contains(entry.id),
            showsProvider: !query.isEmpty || rail == .favorites,
            shortcut: index < 9 ? index + 1 : nil,
            toggleFavorite: { toggleFavorite(entry) },
            choose: { choose(entry) }
        )
        .onHover { if $0 { highlighted = index } }
    }

    private func emptyMessage(_ entries: [ModelEntry]) -> String? {
        guard entries.isEmpty else { return nil }
        if !query.isEmpty { return "No models match “\(query)”." }
        switch rail {
        case .favorites:
            return "Star models to keep them here."
        case .provider(let provider):
            let status = center.status(of: provider)
            if let status, !status.ready { return status.note ?? "\(provider.displayName) isn't available." }
            if let error = center.modelErrors[provider] { return "Couldn't load models: \(error)" }
            return "Loading models…"
        }
    }

    // MARK: Data

    private var favorites: Set<String> {
        Set(favoritesRaw.split(separator: ",").map(String.init))
    }

    private func toggleFavorite(_ entry: ModelEntry) {
        var set = favorites
        if set.contains(entry.id) { set.remove(entry.id) } else { set.insert(entry.id) }
        favoritesRaw = set.sorted().joined(separator: ",")
    }

    private func entries(for provider: AgentProvider, includeOlder: Bool) -> [ModelEntry] {
        guard center.status(of: provider)?.ready != false else { return [] }
        guard let models = center.models[provider] else { return [] }
        if models.isEmpty { return [ModelEntry(provider: provider, info: nil)] }
        return models.filter { includeOlder || !$0.isSecondary }.map { ModelEntry(provider: provider, info: $0) }
    }

    private func olderModels(_ provider: AgentProvider) -> [ModelInfo] {
        (center.models[provider] ?? []).filter(\.isSecondary)
    }

    private var visibleEntries: [ModelEntry] {
        let needle = query.trimmingCharacters(in: .whitespaces).lowercased()
        if !needle.isEmpty {
            return AgentProvider.allCases.flatMap { entries(for: $0, includeOlder: true) }.filter { entry in
                [entry.name, entry.info?.id ?? "", entry.provider.displayName]
                    .contains { $0.lowercased().contains(needle) }
            }
        }
        switch rail {
        case .favorites:
            let favorites = favorites
            return AgentProvider.allCases.flatMap { entries(for: $0, includeOlder: true) }.filter { favorites.contains($0.id) }
        case .provider(let provider):
            var list = entries(for: provider, includeOlder: false)
            if showsOlder { list += olderModels(provider).map { ModelEntry(provider: provider, info: $0) } }
            return list
        }
    }

    private func isCurrent(_ entry: ModelEntry) -> Bool {
        guard model.activeProvider == entry.provider else { return false }
        return entry.info?.id == model.activeModel?.id
    }

    // MARK: Actions

    private func move(_ delta: Int) {
        let count = visibleEntries.count
        guard count > 0 else { return }
        highlighted = (highlighted + delta + count) % count
    }

    private func choose(at index: Int) {
        let entries = visibleEntries
        guard entries.indices.contains(index) else { return }
        choose(entries[index])
    }

    private func choose(_ entry: ModelEntry) {
        if let info = entry.info {
            model.choose(model: info, of: entry.provider)
        } else {
            model.startDraftThread(provider: entry.provider)
        }
        dismiss()
    }

    /// ⌘1…⌘9 pick the visible models.
    private var shortcuts: some View {
        ForEach(1...9, id: \.self) { number in
            Button("") { choose(at: number - 1) }
                .keyboardShortcut(KeyEquivalent(Character(String(number))), modifiers: .command)
                .hidden()
        }
    }

    // MARK: Footer

    private var footer: some View {
        HStack(spacing: 10) {
            if case .provider(let provider) = rail, query.isEmpty, let status = center.status(of: provider) {
                Image(systemName: status.ready ? "checkmark.circle.fill" : "exclamationmark.triangle.fill")
                    .foregroundStyle(status.ready ? .green : .orange)
                Text(status.ready ? "\(provider.displayName) \(status.versionNumber ?? "")" : (status.note ?? "Not available"))
                    .lineLimit(1)
                    .truncationMode(.tail)
                    .foregroundStyle(.secondary)
            } else {
                Text("Picking another agent's model starts a new chat.")
                    .foregroundStyle(.secondary)
            }
            Spacer()
            Button {
                Task { await center.loadModels(refresh: true) }
            } label: {
                Label("Refresh", systemImage: "arrow.clockwise")
            }
            .buttonStyle(.borderless)
            .help("Ask the agents for their latest models")
        }
        .font(.caption)
        .padding(.horizontal, 12)
        .padding(.vertical, 8)
    }
}

private struct ModelRow: View {
    let entry: ModelEntry
    let isCurrent: Bool
    let isHighlighted: Bool
    let isFavorite: Bool
    let showsProvider: Bool
    let shortcut: Int?
    let toggleFavorite: () -> Void
    let choose: () -> Void
    @State private var isHovered = false

    var body: some View {
        HStack(spacing: 10) {
            Image(systemName: entry.provider.symbolName)
                .fontWeight(.semibold)
                .foregroundStyle(entry.provider.tint)
                .frame(width: 16)
            VStack(alignment: .leading, spacing: 1) {
                HStack(spacing: 6) {
                    Text(entry.name)
                        .lineLimit(1)
                    if isCurrent {
                        Image(systemName: "checkmark")
                            .font(.system(size: 10, weight: .bold))
                            .foregroundStyle(.tint)
                    }
                }
                if let subtitle = showsProvider ? entry.provider.displayName : entry.info?.description {
                    Text(subtitle)
                        .font(.caption)
                        .foregroundStyle(.secondary)
                        .lineLimit(1)
                }
            }
            Spacer(minLength: 4)
            if isHovered || isFavorite {
                Button(action: toggleFavorite) {
                    Image(systemName: isFavorite ? "star.fill" : "star")
                        .font(.system(size: 11))
                        .foregroundStyle(isFavorite ? AnyShapeStyle(.yellow) : AnyShapeStyle(.tertiary))
                }
                .buttonStyle(.plain)
                .help(isFavorite ? "Remove from favorites" : "Add to favorites")
            }
            if let shortcut {
                Text("⌘\(shortcut)")
                    .font(.caption.monospacedDigit())
                    .foregroundStyle(.secondary)
                    .padding(.horizontal, 5)
                    .padding(.vertical, 2)
                    .background(.primary.opacity(0.07), in: .rect(cornerRadius: 5))
            }
        }
        .padding(.horizontal, 8)
        .padding(.vertical, 6)
        .background(isHighlighted ? AnyShapeStyle(.primary.opacity(0.08)) : AnyShapeStyle(.clear), in: .rect(cornerRadius: 8))
        .contentShape(.rect)
        .onTapGesture(perform: choose)
        .onHover { isHovered = $0 }
    }
}

/// Reasoning levels for the chat's current model.
private struct ReasoningColumn: View {
    let model: AssistantModel

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            HStack {
                Text("Reasoning")
                    .foregroundStyle(.secondary)
                Spacer()
                if let current = model.activeModel {
                    Text(current.shortName)
                        .font(.caption)
                        .foregroundStyle(.tertiary)
                        .lineLimit(1)
                }
            }
            .padding(.horizontal, 12)
            .padding(.vertical, 10)
            Divider().padding(.horizontal, 10)

            if let current = model.activeModel, !current.efforts.isEmpty {
                ScrollView {
                    VStack(spacing: 2) {
                        if current.defaultEffort == nil {
                            effortRow(title: "Agent default", effort: nil, isDefault: false)
                        }
                        ForEach(current.efforts, id: \.self) { effort in
                            effortRow(title: ReasoningEffort.title(effort), effort: effort, isDefault: effort == current.defaultEffort)
                        }
                    }
                    .padding(6)
                }
            } else {
                Text("This model has no reasoning levels.")
                    .font(.callout)
                    .foregroundStyle(.secondary)
                    .padding(12)
                Spacer()
            }
        }
    }

    private func effortRow(title: String, effort: String?, isDefault: Bool) -> some View {
        let selected = model.activeEffort == effort
        return Button {
            model.choose(effort: effort)
        } label: {
            HStack {
                Text(title)
                Spacer()
                if isDefault {
                    Text("Default").font(.caption).foregroundStyle(.tertiary)
                }
                if selected {
                    Image(systemName: "checkmark")
                        .font(.system(size: 10, weight: .bold))
                        .foregroundStyle(.tint)
                }
            }
            .padding(.horizontal, 8)
            .padding(.vertical, 6)
            .background(selected ? AnyShapeStyle(.primary.opacity(0.06)) : AnyShapeStyle(.clear), in: .rect(cornerRadius: 8))
            .contentShape(.rect)
        }
        .buttonStyle(.plain)
    }
}

/// Reasoning effort as signal bars: one bar per level the model offers, filled up to the current one.
struct EffortBars: View {
    let effort: String
    let levels: [String]

    private static let order = ["minimal", "low", "medium", "high", "xhigh", "max", "ultra"]

    var body: some View {
        let scale = levels.isEmpty ? Array(Self.order[1...4]) : levels
        let level = (scale.firstIndex(of: effort) ?? Self.order.firstIndex(of: effort).map { min($0, scale.count - 1) } ?? 0) + 1
        HStack(alignment: .bottom, spacing: 1.5) {
            ForEach(0..<scale.count, id: \.self) { index in
                Capsule()
                    .fill(index < level ? AnyShapeStyle(.secondary) : AnyShapeStyle(.quaternary))
                    .frame(width: 3, height: 5 + CGFloat(index) * 8 / CGFloat(max(scale.count - 1, 1)))
            }
        }
        .frame(height: 13, alignment: .bottom)
        .help("Reasoning: \(ReasoningEffort.title(effort))")
        .accessibilityLabel("Reasoning \(ReasoningEffort.title(effort))")
    }
}
