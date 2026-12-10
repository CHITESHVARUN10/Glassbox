import SwiftUI

@main
struct GlassboxApp: App {
    @State private var appModel = AppModel()
    @State private var themeStore = ThemeStore()

    var body: some Scene {
        Window("Glassbox", id: "main") {
            RootView()
                .environment(appModel)
                .environment(themeStore)
                .frame(minWidth: 960, minHeight: 620)
                .onReceive(NotificationCenter.default.publisher(for: NSApplication.willTerminateNotification)) { _ in
                    // Stop agent CLIs cleanly instead of leaving orphans.
                    appModel.core.shutdownAgents()
                }
        }
        .defaultSize(width: 1440, height: 900)
        .windowToolbarStyle(.unified)
        .commands {
            SidebarCommands()
            InspectorCommands()
            GlassboxCommands(appModel: appModel)
        }

        Settings {
            SettingsView()
                .environment(themeStore)
        }
        .defaultSize(width: 820, height: 880)
    }
}

/// Menu bar commands.
struct GlassboxCommands: Commands {
    let appModel: AppModel

    var body: some Commands {
        CommandGroup(replacing: .newItem) {
            Button("Open Folder…") { appModel.isPickingFolder = true }
                .keyboardShortcut("o")
            Button("Clone Repository…") { appModel.isShowingCloneSheet = true }
                .keyboardShortcut("o", modifiers: [.command, .shift])
            Divider()
            Button("Close Project") { appModel.requestCloseProject() }
                .keyboardShortcut("w", modifiers: [.command, .shift])
                .disabled(appModel.workspace == nil)
        }
        CommandGroup(replacing: .saveItem) {
            Button("Save") { appModel.workspace?.saveActiveDocument() }
                .keyboardShortcut("s")
                .disabled(appModel.workspace?.activeDocument?.isDirty != true)
            Button("Save All") { appModel.workspace?.saveAllDocuments() }
                .keyboardShortcut("s", modifiers: [.command, .option])
                .disabled(appModel.workspace?.hasUnsavedChanges != true)
        }
        CommandMenu("Assistant") {
            Button("Toggle Assistant") { appModel.workspace?.showsAssistant.toggle() }
                .keyboardShortcut("0", modifiers: [.command, .option])
                .disabled(appModel.workspace == nil)
        }
    }
}
