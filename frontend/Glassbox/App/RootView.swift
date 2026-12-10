import SwiftUI

/// Switches between the home screen and an open project, and hosts app-wide sheets/alerts.
struct RootView: View {
    @Environment(AppModel.self) private var appModel
    @Environment(ThemeStore.self) private var themeStore
    @Environment(\.openSettings) private var openSettings

    var body: some View {
        @Bindable var appModel = appModel
        let theme = themeStore.theme

        Group {
            if let workspace = appModel.workspace {
                WorkspaceView(model: workspace)
                    .id(workspace.project.id)
            } else {
                HomeView()
            }
        }
        .containerBackground(for: .window) { GlassBackdrop(theme: theme) }
        .tint(theme.accent)
        .preferredColorScheme(theme.isDark ? .dark : .light)
        .fileImporter(isPresented: $appModel.isPickingFolder, allowedContentTypes: [.folder]) { result in
            switch result {
            case .success(let url): Task { await appModel.openFolder(at: url) }
            case .failure(let error): appModel.present(error)
            }
        }
        .fileDialogConfirmationLabel("Open")
        .task {
            // Development: `--settings` opens the Settings window at launch (for screenshots).
            if ProcessInfo.processInfo.arguments.contains("--settings") {
                try? await Task.sleep(for: .seconds(1))
                openSettings()
            }
        }
        .sheet(isPresented: $appModel.isShowingCloneSheet) {
            CloneRepositorySheet()
        }
        .confirmationDialog(
            "Close project with unsaved changes?",
            isPresented: $appModel.isConfirmingCloseProject
        ) {
            Button("Save All and Close") {
                Task {
                    if await appModel.workspace?.saveAll() == true { appModel.closeProject() }
                }
            }
            Button("Discard Changes", role: .destructive) { appModel.closeProject() }
            Button("Cancel", role: .cancel) {}
        }
        .alert(
            "Something went wrong",
            isPresented: Binding(
                get: { appModel.errorMessage != nil },
                set: { if !$0 { appModel.errorMessage = nil } }
            )
        ) {
            Button("OK", role: .cancel) {}
        } message: {
            Text(appModel.errorMessage ?? "")
        }
    }
}
