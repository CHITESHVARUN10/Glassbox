import GlassboxCore
import SwiftUI
import UniformTypeIdentifiers

/// The launch screen: brand, primary actions and recent projects.
struct HomeView: View {
    @Environment(AppModel.self) private var appModel
    @Environment(ThemeStore.self) private var themeStore
    @State private var isDropTargeted = false

    var body: some View {
        let theme = themeStore.theme

        GlassEffectContainer(spacing: 24) {
            HStack(alignment: .top, spacing: 24) {
                welcomePanel(theme: theme)
                    .frame(width: 360)
                RecentProjectsPanel()
                    .frame(maxWidth: 560)
            }
            .frame(maxHeight: 520)
        }
        .padding(40)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .overlay {
            if isDropTargeted {
                RoundedRectangle(cornerRadius: 28)
                    .strokeBorder(theme.accent, style: StrokeStyle(lineWidth: 2, dash: [8, 6]))
                    .padding(16)
                    .allowsHitTesting(false)
            }
        }
        .dropDestination(for: URL.self) { urls, _ in
            guard let url = urls.first(where: \.hasDirectoryPath) else { return false }
            Task { await appModel.openFolder(at: url) }
            return true
        } isTargeted: { isDropTargeted = $0 }
        .toolbar {
            ToolbarItem(placement: .principal) { Text("") }
        }
    }

    private func welcomePanel(theme: Theme) -> some View {
        VStack(alignment: .leading, spacing: 18) {
            Image(systemName: "cube.transparent")
                .font(.system(size: 54, weight: .thin))
                .foregroundStyle(theme.accent.gradient)
                .padding(.bottom, 4)

            VStack(alignment: .leading, spacing: 6) {
                Text("Glassbox")
                    .font(.system(size: 34, weight: .semibold, design: .rounded))
                Text("See inside your software.")
                    .font(.title3)
                    .foregroundStyle(.secondary)
            }

            Text("Open a project and ask how it works. Glassbox explains with animated, code-linked diagrams, using the coding agents you already have.")
                .font(.callout)
                .foregroundStyle(.secondary)
                .fixedSize(horizontal: false, vertical: true)

            Spacer(minLength: 8)

            VStack(spacing: 10) {
                Button {
                    appModel.isPickingFolder = true
                } label: {
                    Label("Open Folder…", systemImage: "folder")
                        .frame(maxWidth: .infinity)
                }
                .buttonStyle(.glassProminent)
                .controlSize(.large)
                .keyboardShortcut("o")

                Button {
                    appModel.isShowingCloneSheet = true
                } label: {
                    Label("Clone Repository…", systemImage: "arrow.down.circle")
                        .frame(maxWidth: .infinity)
                }
                .buttonStyle(.glass)
                .controlSize(.large)
            }

            Text("Tip: drop a folder anywhere on this window.")
                .font(.caption)
                .foregroundStyle(.tertiary)
                .frame(maxWidth: .infinity)

            Text("Core v\(coreVersion())")
                .font(.caption2.monospaced())
                .foregroundStyle(.quaternary)
                .frame(maxWidth: .infinity)
        }
        .padding(28)
        .frame(maxHeight: .infinity)
        .glassPanel(cornerRadius: 28)
    }
}

/// Recent projects list with context actions.
private struct RecentProjectsPanel: View {
    @Environment(AppModel.self) private var appModel

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text("Recent Projects")
                .font(.headline)
                .foregroundStyle(.secondary)
                .padding(.horizontal, 8)

            if appModel.recentProjects.isEmpty {
                ContentUnavailableView(
                    "No Projects Yet",
                    systemImage: "square.stack.3d.up.slash",
                    description: Text("Open a folder or clone a repository to get started.")
                )
                .frame(maxHeight: .infinity)
            } else {
                ScrollView {
                    LazyVStack(spacing: 4) {
                        ForEach(appModel.recentProjects, id: \.id) { project in
                            RecentProjectRow(project: project)
                        }
                    }
                }
                .scrollIndicators(.never)
            }
        }
        .padding(20)
        .frame(maxHeight: .infinity, alignment: .top)
        .glassPanel(cornerRadius: 28)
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
