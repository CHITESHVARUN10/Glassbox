import AppKit
import GlassboxCore
import Testing
@testable import Glassbox

@MainActor struct ReaderTests {
    private func clip(section: String?, whole: Bool = false) -> ReaderClip {
        ReaderClip(
            image: nil, imageURL: URL(filePath: "/tmp/clip.png"), text: "Each term begins with an election.",
            section: section, context: nil, sourceTitle: "Raft", sourceURL: "https://example.com/raft",
            wholeArticle: whole
        )
    }

    @Test func clipsLabelThemselvesAndBecomeReadingClips() {
        #expect(clip(section: "Leader election › Terms").label == "Leader election › Terms")
        #expect(clip(section: "").label == "Raft")
        #expect(clip(section: "Intro", whole: true).label == "Raft")

        let sent = clip(section: "Intro").readingClip
        #expect(sent.sourceTitle == "Raft")
        #expect(sent.sourceUrl == "https://example.com/raft")
        #expect(sent.imagePath == "/tmp/clip.png")
        #expect(sent.wholeArticle == false)
    }

    @Test func pdfContextSurroundsTheClippedText() {
        let page = String(repeating: "a", count: 2000) + "THE CLIP" + String(repeating: "b", count: 2000)
        let context = PDFOutlineLookup.context(around: "THE CLIP", in: page, radius: 100)
        #expect(context?.contains("THE CLIP") == true)
        #expect(context?.count == 100 + "THE CLIP".count + 100)
        // Text that isn't on the page: the start of the page instead.
        #expect(PDFOutlineLookup.context(around: "missing", in: page, radius: 10)?.count == 20)
        #expect(PDFOutlineLookup.context(around: "x", in: "  ") == nil)
    }

    @Test func clipImagesAreScaledDownToTheLimit() throws {
        let image = NSImage(size: CGSize(width: 3000, height: 1000), flipped: false) { rect in
            NSColor.systemBlue.setFill()
            rect.fill()
            return true
        }
        let data = try #require(ClipStore.pngData(image, maxPixels: 600))
        let bitmap = try #require(NSBitmapImageRep(data: data))
        #expect(bitmap.pixelsWide == 600)
        #expect(bitmap.pixelsHigh == 200)
    }

    @Test func addressesThatAreNeitherLinksNorFilesAreRejected() {
        let reader = ReaderModel()
        reader.open("not a link")
        #expect(reader.errorMessage?.contains("isn't a web address") == true)
        #expect(reader.content == .empty)
        reader.open("   ")
        #expect(reader.content == .empty)
    }
}
