import AppKit
import GlassboxCore
import SwiftUI
import UniformTypeIdentifiers
import WebKit

/// Saving and copying diagrams for use outside Glassbox: PNG and SVG images, and a single HTML
/// page that plays the walkthrough in any browser. Rust draws the SVG (and the page); PNGs are
/// that SVG rendered by WebKit, so they match what a browser shows.
enum DiagramExporter {
    enum Format: CaseIterable {
        case png, svg, html

        var title: String {
            switch self {
            case .png: "PNG Image…"
            case .svg: "SVG Image…"
            case .html: "Interactive Web Page…"
            }
        }

        var symbolName: String {
            switch self {
            case .png: "photo"
            case .svg: "square.on.circle"
            case .html: "safari"
            }
        }

        var contentType: UTType {
            switch self {
            case .png: .png
            case .svg: .svg
            case .html: .html
            }
        }
    }

    /// The source laid out to `layout`'s shape (compare diagrams fit the canvas they were in).
    static func aspect(of layout: DiagramLayout) -> Double {
        layout.isCompare && layout.height > 0 ? layout.width / layout.height : 0
    }

    static func data(for format: Format, source: String, layout: DiagramLayout, isDark: Bool) async throws -> Data {
        let aspect = aspect(of: layout)
        switch format {
        case .svg:
            return Data(try exportDiagram(source: source, format: .svg, dark: isDark, aspect: aspect).utf8)
        case .html:
            return Data(try exportDiagram(source: source, format: .html, dark: isDark, aspect: aspect).utf8)
        case .png:
            let svg = try exportDiagram(source: source, format: .svg, dark: isDark, aspect: aspect)
            return try await SVGRasterizer.png(svg: svg)
        }
    }

    /// Ask where to save, then write the file.
    static func save(_ format: Format, source: String, layout: DiagramLayout, isDark: Bool) {
        let panel = NSSavePanel()
        panel.title = "Export Diagram"
        panel.allowedContentTypes = [format.contentType]
        panel.canCreateDirectories = true
        panel.nameFieldStringValue = fileName(for: layout)
        if let window = NSApp.keyWindow {
            panel.beginSheetModal(for: window) { response in
                guard response == .OK, let url = panel.url else { return }
                Task { await write(format, source: source, layout: layout, isDark: isDark, to: url) }
            }
        } else if panel.runModal() == .OK, let url = panel.url {
            Task { await write(format, source: source, layout: layout, isDark: isDark, to: url) }
        }
    }

    static func write(_ format: Format, source: String, layout: DiagramLayout, isDark: Bool, to url: URL) async {
        do {
            let data = try await data(for: format, source: source, layout: layout, isDark: isDark)
            try data.write(to: url, options: .atomic)
        } catch {
            let alert = NSAlert()
            alert.messageText = "Couldn't export the diagram"
            alert.informativeText = error.userMessage
            alert.runModal()
        }
    }

    /// Put the diagram on the clipboard as an image (PNG, plus the SVG for apps that take it).
    static func copyImage(source: String, layout: DiagramLayout, isDark: Bool) async {
        guard let png = try? await data(for: .png, source: source, layout: layout, isDark: isDark) else { return }
        let svg = try? data(forSVG: source, layout: layout, isDark: isDark)
        let pasteboard = NSPasteboard.general
        pasteboard.clearContents()
        pasteboard.setData(png, forType: .png)
        if let svg { pasteboard.setData(svg, forType: NSPasteboard.PasteboardType(UTType.svg.identifier)) }
    }

    private static func data(forSVG source: String, layout: DiagramLayout, isDark: Bool) throws -> Data {
        Data(try exportDiagram(source: source, format: .svg, dark: isDark, aspect: aspect(of: layout)).utf8)
    }

    static func fileName(for layout: DiagramLayout) -> String {
        let title = layout.title?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
        let cleaned = title
            .components(separatedBy: CharacterSet(charactersIn: "/\\:?%*|\"<>"))
            .joined(separator: "-")
        return cleaned.isEmpty ? "Diagram" : String(cleaned.prefix(80))
    }
}

/// Renders an SVG to PNG with an offscreen WebKit view (Core SVG, behind `NSImage`, drops font
/// weights and some styling).
@MainActor
final class SVGRasterizer: NSObject, WKNavigationDelegate {
    private var loaded: CheckedContinuation<Void, Error>?

    static func png(svg: String, scale: CGFloat = 2) async throws -> Data {
        let size = svgSize(svg)
        let rasterizer = SVGRasterizer()
        return try await rasterizer.render(svg: svg, size: size, scale: scale)
    }

    /// The `width`/`height` the exporter writes on the root element.
    nonisolated static func svgSize(_ svg: String) -> CGSize {
        func attribute(_ name: String) -> Double? {
            guard let open = svg.range(of: "<svg"),
                  let end = svg.range(of: ">", range: open.upperBound..<svg.endIndex),
                  let found = svg.range(of: " \(name)=\"", range: open.upperBound..<end.lowerBound),
                  let close = svg.range(of: "\"", range: found.upperBound..<end.lowerBound)
            else { return nil }
            return Double(svg[found.upperBound..<close.lowerBound])
        }
        return CGSize(width: max(1, attribute("width") ?? 800), height: max(1, attribute("height") ?? 600))
    }

    private func render(svg: String, size: CGSize, scale: CGFloat) async throws -> Data {
        let webView = WKWebView(frame: CGRect(origin: .zero, size: size))
        webView.navigationDelegate = self
        // Kept in an invisible window: snapshots of a view outside any window can come back blank.
        let window = NSWindow(
            contentRect: CGRect(x: -20_000, y: -20_000, width: size.width, height: size.height),
            styleMask: .borderless, backing: .buffered, defer: false
        )
        window.isReleasedWhenClosed = false
        window.alphaValue = 0
        window.contentView = webView
        window.orderBack(nil)
        defer {
            webView.navigationDelegate = nil
            window.orderOut(nil)
        }
        let page = """
        <!DOCTYPE html><html><head><meta charset="utf-8"><style>html,body{margin:0;padding:0;overflow:hidden}svg{display:block}</style></head><body>\(svg)</body></html>
        """
        try await withCheckedThrowingContinuation { continuation in
            loaded = continuation
            webView.loadHTMLString(page, baseURL: nil)
        }
        let configuration = WKSnapshotConfiguration()
        configuration.rect = CGRect(origin: .zero, size: size)
        configuration.afterScreenUpdates = true
        let image = try await webView.takeSnapshot(configuration: configuration)
        return try Self.png(from: image, size: size, scale: scale)
    }

    private static func png(from image: NSImage, size: CGSize, scale: CGFloat) throws -> Data {
        guard let bitmap = NSBitmapImageRep(
            bitmapDataPlanes: nil,
            pixelsWide: Int((size.width * scale).rounded()),
            pixelsHigh: Int((size.height * scale).rounded()),
            bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true, isPlanar: false,
            colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0
        ) else { throw CocoaError(.fileWriteUnknown) }
        bitmap.size = size
        NSGraphicsContext.saveGraphicsState()
        NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: bitmap)
        NSGraphicsContext.current?.imageInterpolation = .high
        image.draw(in: CGRect(origin: .zero, size: size))
        NSGraphicsContext.restoreGraphicsState()
        guard let data = bitmap.representation(using: .png, properties: [:]) else {
            throw CocoaError(.fileWriteUnknown)
        }
        return data
    }

    nonisolated func webView(_ webView: WKWebView, didFinish navigation: WKNavigation!) {
        MainActor.assumeIsolated { finish(nil) }
    }

    nonisolated func webView(_ webView: WKWebView, didFail navigation: WKNavigation!, withError error: Error) {
        MainActor.assumeIsolated { finish(error) }
    }

    nonisolated func webView(_ webView: WKWebView, didFailProvisionalNavigation navigation: WKNavigation!, withError error: Error) {
        MainActor.assumeIsolated { finish(error) }
    }

    private func finish(_ error: Error?) {
        guard let loaded else { return }
        self.loaded = nil
        if let error { loaded.resume(throwing: error) } else { loaded.resume() }
    }
}

/// The "Export" submenu for a diagram's header menu.
struct DiagramExportMenu: View {
    let layout: DiagramLayout
    let source: String
    @Environment(ThemeStore.self) private var themeStore

    var body: some View {
        Menu("Export", systemImage: "square.and.arrow.up") {
            ForEach(DiagramExporter.Format.allCases, id: \.self) { format in
                Button(format.title, systemImage: format.symbolName) {
                    DiagramExporter.save(format, source: source, layout: layout, isDark: themeStore.theme.isDark)
                }
            }
            Divider()
            Button("Copy as Image", systemImage: "doc.on.clipboard") {
                Task { await DiagramExporter.copyImage(source: source, layout: layout, isDark: themeStore.theme.isDark) }
            }
        }
    }
}
