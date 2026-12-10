import GlassboxCore
import SwiftUI

/// The brand mark: an isometric glass box with highlighted code floating inside. The code
/// draws in once when it appears.
struct GlassCube: View {
    let theme: Theme
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var start = Date.now
    @State private var isRevealed = false

    private static let revealDuration = 1.6

    /// (indent, length, syntax kind) for each line, top to bottom: a little function.
    private static let lines: [(indent: Double, length: Double, kind: HighlightKind)] = [
        (0.00, 0.52, .keyword),
        (0.12, 0.40, .function),
        (0.12, 0.58, .string),
        (0.24, 0.30, .property),
        (0.12, 0.46, .type),
        (0.00, 0.14, .punctuation),
    ]

    var body: some View {
        TimelineView(.animation(paused: reduceMotion || isRevealed)) { context in
            let progress = reduceMotion || isRevealed ? 1 : min(1, context.date.timeIntervalSince(start) / Self.revealDuration)
            Canvas { canvas, size in
                draw(in: &canvas, size: size, progress: progress)
            }
        }
        .task {
            start = .now
            try? await Task.sleep(for: .seconds(Self.revealDuration + 0.1))
            isRevealed = true
        }
        .accessibilityHidden(true)
    }

    private func draw(in canvas: inout GraphicsContext, size: CGSize, progress: Double) {
        let edge = min(size.width, size.height) * 0.42
        let cos30: CGFloat = 0.8660254
        let center = CGPoint(x: size.width / 2, y: size.height * 0.46)
        // Screen point for cube coordinates in 0...1 (x right-front, y left-front, z up).
        func point(_ x: Double, _ y: Double, _ z: Double) -> CGPoint {
            let cx = CGFloat(x - 0.5)
            let cy = CGFloat(y - 0.5)
            let cz = CGFloat(z - 0.5)
            let dx: CGFloat = (cx - cy) * cos30
            let dy: CGFloat = (cx + cy) * 0.5 - cz
            return CGPoint(x: center.x + edge * dx, y: center.y + edge * dy)
        }
        func polygon(_ points: [CGPoint]) -> Path {
            var path = Path()
            path.addLines(points)
            path.closeSubpath()
            return path
        }
        func line(_ a: CGPoint, _ b: CGPoint) -> Path {
            var path = Path()
            path.move(to: a)
            path.addLine(to: b)
            return path
        }

        let accent = theme.accent
        let edgeColor: Color = theme.isDark ? .white : Color(nsColor: theme.text)

        // Light pooling under the box.
        var glow = canvas
        glow.addFilter(.blur(radius: edge * 0.28))
        let floor = point(0.5, 0.5, -0.15)
        glow.fill(
            Path(ellipseIn: CGRect(x: floor.x - edge * 0.8, y: floor.y - edge * 0.18, width: edge * 1.6, height: edge * 0.36)),
            with: .color(accent.opacity(theme.isDark ? 0.45 : 0.3))
        )

        // Back faces (seen through the glass).
        let backLeft = polygon([point(0, 0, 0), point(1, 0, 0), point(1, 0, 1), point(0, 0, 1)])
        let backRight = polygon([point(0, 0, 0), point(0, 1, 0), point(0, 1, 1), point(0, 0, 1)])
        canvas.fill(backLeft, with: .color(edgeColor.opacity(0.025)))
        canvas.fill(backRight, with: .color(edgeColor.opacity(0.035)))
        let hiddenEdges = [
            line(point(0, 0, 0), point(1, 0, 0)),
            line(point(0, 0, 0), point(0, 1, 0)),
            line(point(0, 0, 0), point(0, 0, 1)),
        ]
        for path in hiddenEdges {
            canvas.stroke(path, with: .color(edgeColor.opacity(0.16)), style: StrokeStyle(lineWidth: 1, dash: [3, 4]))
        }

        // Code floating on a plane inside the box, parallel to the left-front face.
        let plane = 0.58
        let lineWidth = edge * 0.045
        for (index, spec) in Self.lines.enumerated() {
            let local = min(1, max(0, (progress - Double(index) * 0.1) / 0.45))
            guard local > 0 else { continue }
            let z = 0.80 - Double(index) * 0.12
            let x0 = 0.16 + spec.indent
            let x1 = x0 + spec.length * local
            canvas.stroke(
                line(point(x0, plane, z), point(x1, plane, z)),
                with: .color(Color(nsColor: theme.color(for: spec.kind)).opacity(0.9)),
                style: StrokeStyle(lineWidth: lineWidth, lineCap: .round)
            )
        }

        // Front faces: thin glass with a sheen.
        let top = polygon([point(0, 0, 1), point(1, 0, 1), point(1, 1, 1), point(0, 1, 1)])
        let left = polygon([point(0, 1, 0), point(1, 1, 0), point(1, 1, 1), point(0, 1, 1)])
        let right = polygon([point(1, 0, 0), point(1, 1, 0), point(1, 1, 1), point(1, 0, 1)])
        canvas.fill(top, with: .linearGradient(
            Gradient(colors: [edgeColor.opacity(0.16), accent.opacity(0.10)]),
            startPoint: point(0, 0, 1), endPoint: point(1, 1, 1)
        ))
        canvas.fill(left, with: .linearGradient(
            Gradient(colors: [edgeColor.opacity(0.07), accent.opacity(0.05)]),
            startPoint: point(0, 1, 1), endPoint: point(1, 1, 0)
        ))
        canvas.fill(right, with: .linearGradient(
            Gradient(colors: [accent.opacity(0.08), edgeColor.opacity(0.02)]),
            startPoint: point(1, 0, 1), endPoint: point(1, 1, 0)
        ))

        // Visible edges; the ones catching light are brighter.
        let visibleEdges: [(Path, Double)] = [
            (line(point(0, 0, 1), point(1, 0, 1)), 0.45),
            (line(point(0, 0, 1), point(0, 1, 1)), 0.45),
            (line(point(1, 0, 1), point(1, 1, 1)), 0.7),
            (line(point(0, 1, 1), point(1, 1, 1)), 0.7),
            (line(point(1, 1, 1), point(1, 1, 0)), 0.55),
            (line(point(0, 1, 1), point(0, 1, 0)), 0.35),
            (line(point(1, 0, 1), point(1, 0, 0)), 0.35),
            (line(point(0, 1, 0), point(1, 1, 0)), 0.3),
            (line(point(1, 0, 0), point(1, 1, 0)), 0.3),
        ]
        for (path, opacity) in visibleEdges {
            canvas.stroke(path, with: .color(edgeColor.opacity(opacity)), lineWidth: 1.2)
        }
        // A glint on the nearest corner.
        let corner = point(1, 1, 1)
        var glint = canvas
        glint.addFilter(.blur(radius: 4))
        glint.fill(Path(ellipseIn: CGRect(x: corner.x - 5, y: corner.y - 5, width: 10, height: 10)), with: .color(edgeColor.opacity(0.5)))
    }
}
