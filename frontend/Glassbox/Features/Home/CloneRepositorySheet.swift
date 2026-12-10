import GlassboxCore
import SwiftUI

/// Collects a repository URL and destination, then clones with the system `git`.
struct CloneRepositorySheet: View {
    @Environment(AppModel.self) private var appModel
    @Environment(\.dismiss) private var dismiss

    @State private var url = ""
    @State private var parentDirectory = CloneRepositorySheet.defaultParentDirectory
    @State private var isPickingDestination = false
    @State private var isCloning = false
    @State private var errorMessage: String?

    private var folderName: String? {
        repositoryFolderName(url: url.trimmingCharacters(in: .whitespacesAndNewlines))
    }

    private var destinationPreview: String {
        let base = (parentDirectory.path(percentEncoded: false) as NSString).abbreviatingWithTildeInPath
        return (base as NSString).appendingPathComponent(folderName ?? "…")
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 18) {
            HStack(spacing: 12) {
                Image(systemName: "arrow.down.circle")
                    .font(.system(size: 28, weight: .light))
                    .foregroundStyle(.tint)
                VStack(alignment: .leading, spacing: 2) {
                    Text("Clone Repository").font(.title3.weight(.semibold))
                    Text("Uses your system git, so your SSH keys and credential helpers work.")
                        .font(.callout)
                        .foregroundStyle(.secondary)
                }
            }

            VStack(alignment: .leading, spacing: 6) {
                Text("Repository URL").font(.subheadline.weight(.medium))
                TextField("https://github.com/owner/repo.git", text: $url)
                    .textFieldStyle(.roundedBorder)
                    .font(.body.monospaced())
                    .disabled(isCloning)
                    .onSubmit(clone)
            }

            VStack(alignment: .leading, spacing: 6) {
                Text("Clone Into").font(.subheadline.weight(.medium))
                HStack {
                    Text(destinationPreview)
                        .font(.callout.monospaced())
                        .foregroundStyle(.secondary)
                        .lineLimit(1)
                        .truncationMode(.middle)
                        .frame(maxWidth: .infinity, alignment: .leading)
                    Button("Choose…") { isPickingDestination = true }
                        .disabled(isCloning)
                }
            }

            if let errorMessage {
                Label(errorMessage, systemImage: "exclamationmark.triangle.fill")
                    .font(.callout)
                    .foregroundStyle(.red)
                    .fixedSize(horizontal: false, vertical: true)
            }

            HStack {
                if isCloning {
                    ProgressView().controlSize(.small)
                    Text("Cloning…").foregroundStyle(.secondary)
                }
                Spacer()
                Button("Cancel", role: .cancel) { dismiss() }
                    .keyboardShortcut(.cancelAction)
                    .disabled(isCloning)
                Button("Clone", action: clone)
                    .keyboardShortcut(.defaultAction)
                    .buttonStyle(.glassProminent)
                    .disabled(folderName == nil || isCloning)
            }
        }
        .padding(24)
        .frame(width: 520)
        .fileImporter(isPresented: $isPickingDestination, allowedContentTypes: [.folder]) { result in
            if case .success(let url) = result { parentDirectory = url }
        }
        .interactiveDismissDisabled(isCloning)
    }

    private func clone() {
        guard folderName != nil, !isCloning else { return }
        isCloning = true
        errorMessage = nil
        Task {
            do {
                try await appModel.cloneRepository(url: url, into: parentDirectory)
                dismiss()
            } catch {
                errorMessage = error.userMessage
            }
            isCloning = false
        }
    }

    /// `~/Developer` if it exists (the Xcode convention), otherwise the home folder.
    static var defaultParentDirectory: URL {
        let developer = URL.homeDirectory.appending(path: "Developer", directoryHint: .isDirectory)
        var isDirectory: ObjCBool = false
        if FileManager.default.fileExists(atPath: developer.path(percentEncoded: false), isDirectory: &isDirectory),
           isDirectory.boolValue {
            return developer
        }
        return .homeDirectory
    }
}
