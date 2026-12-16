import GlassboxCore
import SwiftUI
import UniformTypeIdentifiers

/// The launch screen: the glass box, primary actions, recent projects and agent readiness.
struct HomeView: View {
    @Environment(AppModel.self) private var appModel
    @Environment(ThemeStore.self) private var themeStore
    @State private var isDropTargeted = false

    var body: some View {
        let theme = themeStore.theme

        GeometryReader { proxy in
        ScrollView {
            VStack(alignment: .leading, spacing: 40) {
                hero(theme: theme)
                GlassEffectContainer(spacing: 20) {
                    HStack(alignment: .top, spacing: 20) {
                        RecentProjectsPanel(isDropTargeted: isDropTargeted)
                            .frame(maxWidth: .infinity)
                        AgentsPanel()
                            .frame(width: 280)
                    }
                }
            }
            .frame(maxWidth: 940, alignment: .leading)
            .padding(.horizontal, 48)
            .padding(.vertical, 40)
            .frame(maxWidth: .infinity, minHeight: proxy.size.height * 0.92)
        }
        .scrollIndicators(.never)
        .scrollBounceBehavior(.basedOnSize)
        }
        .dropDestination(for: URL.self) { urls, _ in
            guard let url = urls.first(where: \.hasDirectoryPath) else { return false }
            Task { await appModel.openFolder(at: url) }
            return true
        } isTargeted: { isDropTargeted = $0 }
        .toolbar {
            ToolbarItem(placement: .primaryAction) {
                ThemeToolbarButton()
            }
        }
        .task { await appModel.agents.detectProviders() }
    }

    private func hero(theme: Theme) -> some View {
        HStack(alignment: .center, spacing: 36) {
            GlassCube(theme: theme)
                .frame(width: 230, height: 250)

            VStack(alignment: .leading, spacing: 14) {
                Text("Glassbox")
                    .font(.system(size: 46, weight: .semibold).width(.expanded))
                    .tracking(-0.5)
                Text("See inside your software.")
                    .font(.title2)
                    .foregroundStyle(.secondary)
                Text("Open a project, read its code and ask how it works. Answers point to the exact lines, using the coding agents you already have.")
                    .font(.body)
                    .foregroundStyle(.secondary)
                    .frame(maxWidth: 460, alignment: .leading)
                    .fixedSize(horizontal: false, vertical: true)
                    .padding(.bottom, 6)

                HStack(spacing: 10) {
                    Button {
                        appModel.isPickingFolder = true
                    } label: {
                        Label("Open Folder…", systemImage: "folder")
                            .padding(.horizontal, 4)
                    }
                    .buttonStyle(.glassProminent)
                    .help("Open a local folder (⌘O)")

                    Button {
                        appModel.isShowingCloneSheet = true
                    } label: {
                        Label("Clone Repository…", systemImage: "arrow.down.circle")
                            .foregroundStyle(.primary)
                            .padding(.horizontal, 14)
                            .padding(.vertical, 7)
                            .contentShape(.capsule)
                    }
                    .buttonStyle(.plain)
                    .glassSurface(in: .capsule, interactive: true)
                    .help("Clone a git repository (⇧⌘O)")

                    Button {
                        Task { await appModel.openReadingRoom() }
                    } label: {
                        Label("Read an Article…", systemImage: "text.book.closed")
                            .foregroundStyle(.primary)
                            .padding(.horizontal, 14)
                            .padding(.vertical, 7)
                            .contentShape(.capsule)
                    }
                    .buttonStyle(.plain)
                    .glassSurface(in: .capsule, interactive: true)
                    .help("Read a blog post, article or PDF and clip parts of it to have them explained")
                }
                .controlSize(.large)
            }
        }
    }
}

/// Recent projects, with folder drop.
private struct RecentProjectsPanel: View {
    @Environment(AppModel.self) private var appModel
    let isDropTargeted: Bool

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            Text("Recent")
                .font(.headline)
                .padding(.horizontal, 10)
                .padding(.top, 4)

            if appModel.recentProjects.isEmpty {
                VStack(spacing: 8) {
                    Image(systemName: "square.dashed")
                        .font(.system(size: 30, weight: .light))
                        .foregroundStyle(.tertiary)
                    Text("Projects you open show up here.")
                        .foregroundStyle(.secondary)
                    Text("Open a folder, clone a repository, or drop a folder on this window.")
                        .font(.callout)
                        .foregroundStyle(.tertiary)
                        .multilineTextAlignment(.center)
                }
                .frame(maxWidth: .infinity, minHeight: 220)
            } else {
                VStack(spacing: 2) {
                    ForEach(appModel.recentProjects.prefix(8), id: \.id) { project in
                        RecentProjectRow(project: project)
                    }
                }
                Text("Drop a folder on this window to open it.")
                    .font(.caption)
                    .foregroundStyle(.tertiary)
                    .padding(.horizontal, 10)
                    .padding(.top, 4)
            }
        }
        .padding(14)
        .frame(maxWidth: .infinity, alignment: .topLeading)
        .glassPanel(cornerRadius: 22)
        .overlay {
            if isDropTargeted {
                RoundedRectangle(cornerRadius: 22)
                    .strokeBorder(.tint, style: StrokeStyle(lineWidth: 2, dash: [7, 5]))
                    .allowsHitTesting(false)
            }
        }
    }
}

/// Which agent CLIs are ready, so setup problems are visible before the first question.
private struct AgentsPanel: View {
    @Environment(AppModel.self) private var appModel

    var body: some View {
        let center = appModel.agents
        VStack(alignment: .leading, spacing: 12) {
            HStack {
                Text("Agents")
                    .font(.headline)
                Spacer()
                if center.isDetectingProviders {
                    ProgressView().controlSize(.small)
                } else {
                    Button {
                        Task { await center.detectProviders(force: true) }
                    } label: {
                        Image(systemName: "arrow.clockwise")
                    }
                    .buttonStyle(.borderless)
                    .help("Check again")
                }
            }
            ForEach(AgentProvider.allCases) { provider in
                AgentStatusRow(provider: provider, status: center.status(of: provider))
            }
            Text("Glassbox uses the CLIs you're already signed in to. It never sees your credentials.")
                .font(.caption)
                .foregroundStyle(.tertiary)
                .fixedSize(horizontal: false, vertical: true)
        }
        .padding(18)
        .glassPanel(cornerRadius: 22)
    }
}

private struct AgentStatusRow: View {
    let provider: AgentProvider
    let status: ProviderStatus?

    var body: some View {
        HStack(alignment: .firstTextBaseline, spacing: 10) {
            Image(systemName: provider.symbolName)
                .fontWeight(.semibold)
                .foregroundStyle(provider.tint)
                .frame(width: 18)
            VStack(alignment: .leading, spacing: 2) {
                Text(provider.displayName)
                    .font(.callout.weight(.medium))
                Text(Self.inlineMarkdown(detail))
                    .font(.caption)
                    .foregroundStyle(status?.ready == false ? AnyShapeStyle(.orange) : AnyShapeStyle(.secondary))
                    .fixedSize(horizontal: false, vertical: true)
                    .textSelection(.enabled)
            }
            Spacer(minLength: 4)
            Circle()
                .fill(dotColor)
                .frame(width: 7, height: 7)
                .help(status?.ready == true ? "Ready" : "Not ready")
        }
    }

    private var detail: String {
        guard let status else { return "Checking…" }
        if status.ready { return status.versionNumber.map { "Version \($0)" } ?? "Ready" }
        return status.note ?? (status.installed ? "Not ready" : "Not installed")
    }

    static func inlineMarkdown(_ text: String) -> AttributedString {
        (try? AttributedString(markdown: text, options: .init(interpretedSyntax: .inlineOnlyPreservingWhitespace)))
            ?? AttributedString(text)
    }

    private var dotColor: Color {
        guard let status else { return .secondary.opacity(0.4) }
        return status.ready ? .green : .orange
    }
}

private struct RecentProjectRow: View {
    @Environment(AppModel.self) private var appModel
    let project: ProjectRecord
    @State private var isHovered = false

    private var exists: Bool {
        FileManager.default.fileExists(atPath: project.rootPath)
    }

    private var displayPath: String {
        (project.rootPath as NSString).abbreviatingWithTildeInPath
    }

    private var lastOpened: Date {
        Date(timeIntervalSince1970: TimeInterval(project.lastOpenedAt))
    }

    var body: some View {
        Button {
            Task { await appModel.reopen(project) }
        } label: {
            HStack(spacing: 12) {
                Image(systemName: project.isGitRepo ? "arrow.triangle.branch" : "folder")
                    .font(.system(size: 16, weight: .medium))
                    .frame(width: 34, height: 34)
                    .background(.tint.opacity(0.15), in: .rect(cornerRadius: 9))
                    .foregroundStyle(.tint)

                VStack(alignment: .leading, spacing: 2) {
                    HStack(spacing: 6) {
                        Text(project.name)
                            .font(.body.weight(.medium))
                        if !exists {
                            Text("Missing")
                                .font(.caption2.weight(.semibold))
                                .padding(.horizontal, 6)
                                .padding(.vertical, 1)
                                .background(.red.opacity(0.2), in: .capsule)
                                .foregroundStyle(.red)
                        }
                    }
                    Text(displayPath)
                        .font(.caption)
                        .foregroundStyle(.secondary)
                        .lineLimit(1)
                        .truncationMode(.middle)
                }

                Spacer(minLength: 8)

                Text(lastOpened, format: .relative(presentation: .named))
                    .font(.caption)
                    .foregroundStyle(.tertiary)
            }
            .padding(.horizontal, 10)
            .padding(.vertical, 8)
            .contentShape(.rect)
            .background(isHovered ? AnyShapeStyle(.fill.quaternary) : AnyShapeStyle(.clear), in: .rect(cornerRadius: 12))
        }
        .buttonStyle(.plain)
        .onHover { isHovered = $0 }
        .contextMenu {
            Button("Open") { Task { await appModel.reopen(project) } }
            Button("Show in Finder") {
                NSWorkspace.shared.activateFileViewerSelecting([URL(filePath: project.rootPath)])
            }
            .disabled(!exists)
            if let origin = project.originUrl {
                Button("Copy Repository URL") {
                    NSPasteboard.general.clearContents()
                    NSPasteboard.general.setString(origin, forType: .string)
                }
            }
            Divider()
            Button("Remove from Recents", role: .destructive) {
                Task { await appModel.forget(project) }
            }
        }
        .help(project.rootPath)
    }
}
