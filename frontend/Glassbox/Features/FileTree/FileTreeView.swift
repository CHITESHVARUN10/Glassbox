import GlassboxCore
import SwiftUI

/// Sidebar showing the project's files.
struct FileTreeView: View {
    let tree: FileTreeModel
    @Binding var selection: String?

    var body: some View {
        List(selection: $selection) {
            if let error = tree.errorMessage {
                Label(error, systemImage: "exclamationmark.triangle")
                    .foregroundStyle(.red)
            }
            ForEach(tree.roots) { node in
                FileNodeRow(node: node, tree: tree)
            }
        }
        .listStyle(.sidebar)
        .overlay {
            if tree.isLoading && tree.roots.isEmpty {
                ProgressView()
            }
        }
    }
}

private struct FileNodeRow: View {
    let node: FileNode
    let tree: FileTreeModel

    var body: some View {
        if node.isDirectory {
            DisclosureGroup(isExpanded: Binding(
                get: { node.isExpanded },
                set: { tree.setExpanded(node, $0) }
            )) {
                if let children = node.children {
                    if let error = node.loadError {
                        Text(error).font(.caption).foregroundStyle(.red)
                    }
                    ForEach(children) { child in
                        FileNodeRow(node: child, tree: tree)
                    }
                } else {
                    ProgressView().controlSize(.mini)
                }
            } label: {
                Label {
                    Text(node.name)
                } icon: {
                    Image(systemName: node.isExpanded ? "folder.fill" : "folder")
                        .foregroundStyle(.tint)
                }
                // The whole row opens and closes the folder, not just the chevron.
                .frame(maxWidth: .infinity, alignment: .leading)
                .contentShape(.rect)
                .onTapGesture {
                    withAnimation(.snappy(duration: 0.2)) { tree.setExpanded(node, !node.isExpanded) }
                }
            }
        } else {
            Label {
                Text(node.name)
            } icon: {
                Image(systemName: FileIcon.symbol(forFileNamed: node.name, language: node.entry.language))
                    .foregroundStyle(node.entry.language?.tint ?? .secondary)
            }
            .tag(node.id)
        }
    }
}
