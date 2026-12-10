import MarkdownUI
import SwiftUI

/// A Markdown file rendered the way GitHub shows it. Relative links open in the editor and
/// relative images load from the project.
struct MarkdownPreview: View {
    let document: EditorDocument
    let projectRoot: String

    private var baseURL: URL {
        URL(filePath: projectRoot, directoryHint: .isDirectory)
            .appending(path: (document.relativePath as NSString).deletingLastPathComponent, directoryHint: .isDirectory)
    }

    var body: some View {
        ScrollView {
            Markdown(document.text, baseURL: baseURL, imageBaseURL: baseURL)
                .markdownTheme(.glassboxDocument)
                .markdownCodeSyntaxHighlighter(GlassboxCodeHighlighter(theme: themeStore.theme))
                .textSelection(.enabled)
                .frame(maxWidth: 860, alignment: .leading)
                .padding(.horizontal, 40)
                .padding(.vertical, 32)
                .frame(maxWidth: .infinity)
        }
    }

    @Environment(ThemeStore.self) private var themeStore
}
