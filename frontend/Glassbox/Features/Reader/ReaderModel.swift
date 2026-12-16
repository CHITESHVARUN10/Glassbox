import AppKit
import GlassboxCore
import Observation
import PDFKit
import WebKit

/// Something the user clipped in the reader, waiting for their question.
struct ReaderClip: Identifiable {
    let id = UUID()
    /// What the clip looked like (nil for the whole article).
    let image: NSImage?
    let imageURL: URL?
    let text: String
    let section: String?
    let context: String?
    let sourceTitle: String
    let sourceURL: String?
    let wholeArticle: Bool

    var readingClip: ReadingClip {
        ReadingClip(
            sourceTitle: sourceTitle,
            sourceUrl: sourceURL,
            section: section,
            text: text,
            context: context,
            imagePath: imageURL?.path(percentEncoded: false),
            wholeArticle: wholeArticle
        )
    }

    /// A short label: the section, or the article's title.
    var label: String {
        if wholeArticle { return sourceTitle }
        return section.flatMap { $0.isEmpty ? nil : $0 } ?? sourceTitle
    }
}

/// An article or PDF opened for reading, recently.
struct RecentReading: Codable, Hashable, Identifiable {
    var title: String
    var address: String
    var id: String { address }
}

/// The reader: a web page or PDF the user reads next to the assistant, and clips parts of
/// to ask about.
@MainActor @Observable
final class ReaderModel: NSObject {
    enum Content: Equatable {
        case empty
        case web
        case pdf
    }

    private(set) var content: Content = .empty
    /// What the address field shows.
    var address = ""
    private(set) var title = ""
    private(set) var currentURL: URL?
    private(set) var isLoading = false
    private(set) var progress = 0.0
    private(set) var canGoBack = false
    private(set) var canGoForward = false
    var errorMessage: String?
    /// Dragging out a clip.
    var isClipping = false {
        didSet { host.overlay.isActive = isClipping }
    }
    private(set) var isCapturing = false
    private(set) var recents: [RecentReading] = ReaderModel.loadRecents()

    /// Called with each finished clip.
    @ObservationIgnored var onClip: ((ReaderClip) -> Void)?
    @ObservationIgnored let host = ReaderHostView()
    @ObservationIgnored private var observations: [NSKeyValueObservation] = []
    @ObservationIgnored private lazy var webView: WKWebView = makeWebView()
    @ObservationIgnored private lazy var pdfView: PDFView = makePDFView()
    @ObservationIgnored private var pdfTask: Task<Void, Never>?

    override init() {
        super.init()
        host.overlay.onFinish = { [weak self] rect in
            guard let self else { return }
            isClipping = false
            Task { await self.capture(rect) }
        }
        host.overlay.onCancel = { [weak self] in self?.isClipping = false }
    }

    // MARK: Opening

    /// A web address, a path to a PDF or HTML file, or a bare domain.
    func open(_ input: String) {
        let input = input.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !input.isEmpty else { return }
        let expanded = (input as NSString).expandingTildeInPath
        if expanded.hasPrefix("/"), FileManager.default.fileExists(atPath: expanded) {
            open(url: URL(filePath: expanded))
        } else if let url = URL(string: input), let scheme = url.scheme?.lowercased(), ["http", "https", "file"].contains(scheme) {
            open(url: url)
        } else if let url = URL(string: "https://" + input), url.host()?.contains(".") == true {
            open(url: url)
        } else {
            errorMessage = "“\(input)” isn't a web address or a file."
        }
    }

    func open(url: URL) {
        errorMessage = nil
        isClipping = false
        address = url.isFileURL ? url.path(percentEncoded: false) : url.absoluteString
        if url.isFileURL, url.pathExtension.lowercased() == "pdf" {
            guard let document = PDFDocument(url: url) else {
                errorMessage = "Couldn't open \(url.lastPathComponent) as a PDF."
                return
            }
            show(document, url: url)
        } else if url.isFileURL {
            show(.web)
            webView.loadFileURL(url, allowingReadAccessTo: url.deletingLastPathComponent())
        } else {
            show(.web)
            webView.load(URLRequest(url: url))
        }
    }

    func reload() {
        switch content {
        case .web: webView.reload()
        case .pdf: if let currentURL { open(url: currentURL) }
        case .empty: break
        }
    }

    func goBack() { webView.goBack() }
    func goForward() { webView.goForward() }

    func close() {
        pdfTask?.cancel()
        webView.stopLoading()
        isClipping = false
        show(.empty)
        address = ""
        title = ""
        currentURL = nil
    }

    private func show(_ content: Content) {
        self.content = content
        switch content {
        case .web: host.show(webView)
        case .pdf: host.show(pdfView)
        case .empty: host.show(nil)
        }
    }

    private func show(_ document: PDFDocument, url: URL) {
        pdfView.document = document
        show(.pdf)
        currentURL = url
        isLoading = false
        canGoBack = false
        canGoForward = false
        let documentTitle = (document.documentAttributes?[PDFDocumentAttribute.titleAttribute] as? String)?
            .trimmingCharacters(in: .whitespacesAndNewlines)
        title = documentTitle.flatMap { $0.isEmpty ? nil : $0 } ?? url.deletingPathExtension().lastPathComponent
        remember()
    }

    /// A PDF link: download it and show it with PDFKit (text and outline included).
    private func downloadPDF(_ url: URL) {
        pdfTask?.cancel()
        isLoading = true
        address = url.absoluteString
        pdfTask = Task {
            do {
                let (data, _) = try await URLSession.shared.data(from: url)
                try Task.checkCancellation()
                guard let document = PDFDocument(data: data) else { throw URLError(.cannotDecodeContentData) }
                show(document, url: url)
            } catch is CancellationError {
            } catch {
                isLoading = false
                errorMessage = "Couldn't download the PDF: \(error.localizedDescription)"
            }
        }
    }

    // MARK: Recents

    private static let recentsKey = "reader.recents"

    private static func loadRecents() -> [RecentReading] {
        guard let data = UserDefaults.standard.data(forKey: recentsKey) else { return [] }
        return (try? JSONDecoder().decode([RecentReading].self, from: data)) ?? []
    }

    private func remember() {
        guard let currentURL else { return }
        let address = currentURL.isFileURL ? currentURL.path(percentEncoded: false) : currentURL.absoluteString
        let entry = RecentReading(title: title.isEmpty ? address : title, address: address)
        recents = [entry] + recents.filter { $0.address != address }.prefix(11)
        if let data = try? JSONEncoder().encode(recents) {
            UserDefaults.standard.set(data, forKey: Self.recentsKey)
        }
    }

    func forget(_ recent: RecentReading) {
        recents.removeAll { $0 == recent }
        if let data = try? JSONEncoder().encode(recents) {
            UserDefaults.standard.set(data, forKey: Self.recentsKey)
        }
    }

    // MARK: Clipping

    /// Clip a region of the page (in `host` coordinates, top-left origin).
    func capture(_ rect: CGRect) async {
        guard content != .empty, !isCapturing else { return }
        isCapturing = true
        defer { isCapturing = false }
        do {
            let clip: ReaderClip = switch content {
            case .web: try await captureWeb(rect)
            case .pdf: try capturePDF(rect)
            case .empty: throw CancellationError()
            }
            onClip?(clip)
        } catch {
            errorMessage = "Couldn't clip that part of the page: \(error.localizedDescription)"
        }
    }

    /// The whole article's text, to ask about all of it.
    func clipWholeArticle() async {
        guard content != .empty, !isCapturing else { return }
        isCapturing = true
        defer { isCapturing = false }
        var text = ""
        switch content {
        case .web:
            let result = try? await webView.callAsyncJavaScript(ReaderScripts.articleText, contentWorld: .defaultClient)
            text = (result as? String) ?? ""
        case .pdf:
            text = pdfView.document?.string ?? ""
        case .empty:
            break
        }
        guard !text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else {
            errorMessage = "This page has no text to send. Clip a part of it instead."
            return
        }
        onClip?(ReaderClip(
            image: nil, imageURL: nil, text: text, section: nil, context: nil,
            sourceTitle: sourceTitle, sourceURL: sourceAddress, wholeArticle: true
        ))
    }

    private var sourceTitle: String { title.isEmpty ? (currentURL?.host() ?? "Untitled") : title }

    private var sourceAddress: String? {
        guard let currentURL else { return nil }
        return currentURL.isFileURL ? currentURL.path(percentEncoded: false) : currentURL.absoluteString
    }

    private func captureWeb(_ rect: CGRect) async throws -> ReaderClip {
        let rect = host.convert(rect, to: webView).intersection(webView.bounds)
        guard !rect.isEmpty else { throw CancellationError() }
        let configuration = WKSnapshotConfiguration()
        configuration.rect = rect
        configuration.afterScreenUpdates = true
        configuration.snapshotWidth = NSNumber(value: Double(rect.width * (host.window?.backingScaleFactor ?? 2)))
        let image = try await webView.takeSnapshot(configuration: configuration)
        // Page coordinates are CSS pixels: points divided by the page zoom.
        let zoom = max(webView.pageZoom, 0.1)
        let found = try await webView.callAsyncJavaScript(
            ReaderScripts.clipText,
            arguments: [
                "left": rect.minX / zoom, "top": rect.minY / zoom,
                "width": rect.width / zoom, "height": rect.height / zoom,
            ],
            contentWorld: .defaultClient
        )
        let page = (found as? String).flatMap { try? JSONDecoder().decode(ClipText.self, from: Data($0.utf8)) }
        return ReaderClip(
            image: image,
            imageURL: try ClipStore.save(image),
            text: page?.text ?? "",
            section: page?.section,
            context: page?.context,
            sourceTitle: sourceTitle,
            sourceURL: sourceAddress,
            wholeArticle: false
        )
    }

    private func capturePDF(_ rect: CGRect) throws -> ReaderClip {
        let rect = host.convert(rect, to: pdfView).intersection(pdfView.bounds)
        guard !rect.isEmpty, let document = pdfView.document else { throw CancellationError() }
        // The region drawn from the pages themselves (PDFView can't cache its own display).
        let image = renderPDF(rect)
        // The text under the region, page by page.
        var parts: [String] = []
        var firstPage: PDFPage?
        for page in pdfView.visiblePages {
            let pageRect = pdfView.convert(rect, to: page).intersection(page.bounds(for: pdfView.displayBox))
            guard !pageRect.isNull, pageRect.width > 2, pageRect.height > 2 else { continue }
            if let text = page.selection(for: pageRect)?.string?.trimmingCharacters(in: .whitespacesAndNewlines), !text.isEmpty {
                parts.append(text)
            }
            if firstPage == nil { firstPage = page }
        }
        let text = parts.joined(separator: "\n")
        var section: String?
        var context: String?
        if let page = firstPage {
            let index = document.index(for: page)
            let heading = PDFOutlineLookup.heading(in: document, atOrBefore: index)
            section = ["Page \(index + 1)", heading].compactMap(\.self).joined(separator: " · ")
            context = PDFOutlineLookup.context(around: text, in: page.string ?? "")
        }
        return ReaderClip(
            image: image,
            imageURL: try image.map(ClipStore.save),
            text: text,
            section: section,
            context: context,
            sourceTitle: sourceTitle,
            sourceURL: sourceAddress,
            wholeArticle: false
        )
    }

    /// The pages under `rect` (PDF view coordinates), drawn at twice the screen size.
    private func renderPDF(_ rect: CGRect) -> NSImage? {
        let scale = (host.window?.backingScaleFactor ?? 2)
        let width = Int((rect.width * scale).rounded()), height = Int((rect.height * scale).rounded())
        guard width > 0, height > 0, let context = CGContext(
            data: nil, width: width, height: height, bitsPerComponent: 8, bytesPerRow: 0,
            space: CGColorSpace(name: CGColorSpace.sRGB)!, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue
        ) else { return nil }
        context.setFillColor(NSColor.windowBackgroundColor.cgColor)
        context.fill(CGRect(x: 0, y: 0, width: width, height: height))
        context.scaleBy(x: scale, y: scale)
        // View coordinates → context (bottom-left origin).
        if pdfView.isFlipped {
            context.translateBy(x: -rect.minX, y: rect.maxY)
            context.scaleBy(x: 1, y: -1)
        } else {
            context.translateBy(x: -rect.minX, y: -rect.minY)
        }
        for page in pdfView.visiblePages {
            let box = page.bounds(for: pdfView.displayBox)
            var onScreen = pdfView.convert(box, from: page)
            guard onScreen.intersects(rect), box.width > 0, box.height > 0 else { continue }
            context.saveGState()
            if pdfView.isFlipped {
                // Pages draw bottom-up: flip back inside the page's rectangle.
                context.translateBy(x: 0, y: onScreen.minY + onScreen.maxY)
                context.scaleBy(x: 1, y: -1)
                onScreen = onScreen.standardized
            }
            context.translateBy(x: onScreen.minX, y: onScreen.minY)
            context.scaleBy(x: onScreen.width / box.width, y: onScreen.height / box.height)
            context.translateBy(x: -box.minX, y: -box.minY)
            context.setFillColor(NSColor.white.cgColor)
            context.fill(box)
            page.draw(with: pdfView.displayBox, to: context)
            context.restoreGState()
        }
        guard let cgImage = context.makeImage() else { return nil }
        return NSImage(cgImage: cgImage, size: rect.size)
    }

    // MARK: Views

    private func makeWebView() -> WKWebView {
        let configuration = WKWebViewConfiguration()
        configuration.websiteDataStore = .default()
        let webView = WKWebView(frame: .zero, configuration: configuration)
        webView.navigationDelegate = self
        webView.uiDelegate = self
        webView.allowsBackForwardNavigationGestures = true
        webView.allowsMagnification = false
        webView.isInspectable = true
        observations = [
            webView.observe(\.title, options: .new) { [weak self] view, _ in
                MainActor.assumeIsolated { self?.title = view.title ?? "" }
            },
            webView.observe(\.estimatedProgress, options: .new) { [weak self] view, _ in
                MainActor.assumeIsolated { self?.progress = view.estimatedProgress }
            },
            webView.observe(\.isLoading, options: .new) { [weak self] view, _ in
                MainActor.assumeIsolated { self?.isLoading = view.isLoading }
            },
            webView.observe(\.canGoBack, options: .new) { [weak self] view, _ in
                MainActor.assumeIsolated { self?.canGoBack = view.canGoBack }
            },
            webView.observe(\.canGoForward, options: .new) { [weak self] view, _ in
                MainActor.assumeIsolated { self?.canGoForward = view.canGoForward }
            },
            webView.observe(\.url, options: .new) { [weak self] view, _ in
                MainActor.assumeIsolated {
                    guard let self, let url = view.url, self.content == .web else { return }
                    self.currentURL = url
                    self.address = url.isFileURL ? url.path(percentEncoded: false) : url.absoluteString
                }
            },
        ]
        return webView
    }

    private func makePDFView() -> PDFView {
        let view = PDFView()
        view.autoScales = true
        view.displayMode = .singlePageContinuous
        view.displaysPageBreaks = true
        view.backgroundColor = .windowBackgroundColor
        return view
    }
}

extension ReaderModel: WKNavigationDelegate, WKUIDelegate {
    func webView(
        _ webView: WKWebView,
        decidePolicyFor navigationResponse: WKNavigationResponse
    ) async -> WKNavigationResponsePolicy {
        // PDFs open in PDFKit, which can read their text and outline.
        if navigationResponse.isForMainFrame, navigationResponse.response.mimeType == "application/pdf",
           let url = navigationResponse.response.url {
            if url.isFileURL { open(url: url) } else { downloadPDF(url) }
            return .cancel
        }
        return .allow
    }

    func webView(_ webView: WKWebView, didFinish navigation: WKNavigation!) {
        currentURL = webView.url
        title = webView.title ?? ""
        remember()
    }

    func webView(_ webView: WKWebView, didFail navigation: WKNavigation!, withError error: any Error) {
        report(error)
    }

    func webView(_ webView: WKWebView, didFailProvisionalNavigation navigation: WKNavigation!, withError error: any Error) {
        report(error)
    }

    private func report(_ error: any Error) {
        let error = error as NSError
        // Cancelled loads (a new address, a PDF handed to PDFKit) aren't errors.
        if error.domain == NSURLErrorDomain, error.code == NSURLErrorCancelled { return }
        if error.domain == "WebKitErrorDomain", error.code == 102 { return }
        errorMessage = error.localizedDescription
    }

    /// Links that open a new window load here instead.
    func webView(
        _ webView: WKWebView,
        createWebViewWith configuration: WKWebViewConfiguration,
        for navigationAction: WKNavigationAction,
        windowFeatures: WKWindowFeatures
    ) -> WKWebView? {
        if let url = navigationAction.request.url { webView.load(URLRequest(url: url)) }
        return nil
    }
}

/// What the page script found under a clip.
private struct ClipText: Decodable {
    let text: String
    let section: String?
    let context: String?
}

/// Clip images live in Application Support/Glassbox/clips, where agents get them from.
enum ClipStore {
    static var folder: URL {
        URL.applicationSupportDirectory.appending(path: "Glassbox/clips", directoryHint: .isDirectory)
    }

    /// Saves a PNG, at most 2000 pixels on its longer side.
    static func save(_ image: NSImage) throws -> URL {
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        guard let data = pngData(image, maxPixels: 2000) else { throw CocoaError(.fileWriteUnknown) }
        let url = folder.appending(path: "clip-\(UUID().uuidString).png")
        try data.write(to: url, options: .atomic)
        return url
    }

    static func pngData(_ image: NSImage, maxPixels: CGFloat) -> Data? {
        guard let cgImage = image.cgImage(forProposedRect: nil, context: nil, hints: nil) else { return nil }
        let width = CGFloat(cgImage.width), height = CGFloat(cgImage.height)
        let scale = min(1, maxPixels / max(width, height))
        let size = CGSize(width: (width * scale).rounded(), height: (height * scale).rounded())
        guard let context = CGContext(
            data: nil, width: Int(size.width), height: Int(size.height), bitsPerComponent: 8, bytesPerRow: 0,
            space: CGColorSpace(name: CGColorSpace.sRGB)!, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue
        ) else { return nil }
        context.interpolationQuality = .high
        context.draw(cgImage, in: CGRect(origin: .zero, size: size))
        guard let scaled = context.makeImage() else { return nil }
        return NSBitmapImageRep(cgImage: scaled).representation(using: .png, properties: [:])
    }
}

/// Headings and context for PDF clips.
enum PDFOutlineLookup {
    /// The last outline entry starting on or before the page.
    static func heading(in document: PDFDocument, atOrBefore pageIndex: Int) -> String? {
        guard let root = document.outlineRoot else { return nil }
        var best: (index: Int, label: String)?
        func visit(_ item: PDFOutline) {
            for i in 0..<item.numberOfChildren {
                guard let child = item.child(at: i) else { continue }
                if let page = child.destination?.page, let label = child.label?.trimmingCharacters(in: .whitespacesAndNewlines), !label.isEmpty {
                    let index = document.index(for: page)
                    if index <= pageIndex, index >= (best?.index ?? -1) { best = (index, label) }
                }
                visit(child)
            }
        }
        visit(root)
        return best?.label
    }

    /// About 1,500 characters either side of where `clipped` appears in the page's text.
    static func context(around clipped: String, in pageText: String, radius: Int = 1500) -> String? {
        let page = pageText.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !page.isEmpty else { return nil }
        let probe = String(clipped.prefix(60)).trimmingCharacters(in: .whitespacesAndNewlines)
        guard !probe.isEmpty, let found = page.range(of: probe) else {
            return String(page.prefix(radius * 2))
        }
        let start = page.index(found.lowerBound, offsetBy: -radius, limitedBy: page.startIndex) ?? page.startIndex
        let end = page.index(found.lowerBound, offsetBy: clipped.count + radius, limitedBy: page.endIndex) ?? page.endIndex
        return String(page[start..<end])
    }
}

/// Holds the page (web or PDF) with the clip overlay on top. Owned by the model so the page
/// survives SwiftUI moving the reader around.
final class ReaderHostView: NSView {
    let overlay = ClipOverlayView()
    private(set) var page: NSView?

    override init(frame: NSRect) {
        super.init(frame: frame)
        addSubview(overlay)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }

    override var isFlipped: Bool { true }

    func show(_ view: NSView?) {
        guard view !== page else { return }
        page?.removeFromSuperview()
        page = view
        if let view {
            view.frame = bounds
            addSubview(view, positioned: .below, relativeTo: overlay)
        }
        needsLayout = true
    }

    override func setFrameSize(_ newSize: NSSize) {
        super.setFrameSize(newSize)
        needsLayout = true
    }

    override func layout() {
        super.layout()
        page?.frame = bounds
        overlay.frame = bounds
    }
}
