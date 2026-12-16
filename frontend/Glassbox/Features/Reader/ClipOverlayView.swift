import AppKit

/// Drag out a rectangle over the page to clip it. Inactive, it lets every event through.
final class ClipOverlayView: NSView {
    var isActive = false {
        didSet {
            guard isActive != oldValue else { return }
            selection = nil
            needsDisplay = true
            window?.invalidateCursorRects(for: self)
            if isActive { window?.makeFirstResponder(self) }
        }
    }
    /// The finished rectangle, in this view's coordinates (top-left origin).
    var onFinish: ((CGRect) -> Void)?
    var onCancel: (() -> Void)?

    private var start: CGPoint?
    private var selection: CGRect? {
        didSet { needsDisplay = true }
    }

    override var isFlipped: Bool { true }
    override var acceptsFirstResponder: Bool { isActive }

    override func hitTest(_ point: NSPoint) -> NSView? {
        isActive ? super.hitTest(point) : nil
    }

    override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }

    override func resetCursorRects() {
        if isActive { addCursorRect(bounds, cursor: .crosshair) }
    }

    override func mouseDown(with event: NSEvent) {
        start = convert(event.locationInWindow, from: nil)
        selection = nil
    }

    override func mouseDragged(with event: NSEvent) {
        guard let start else { return }
        let point = convert(event.locationInWindow, from: nil)
        selection = CGRect(
            x: min(start.x, point.x), y: min(start.y, point.y),
            width: abs(point.x - start.x), height: abs(point.y - start.y)
        ).intersection(bounds)
    }

    override func mouseUp(with event: NSEvent) {
        defer { start = nil }
        guard let selection, selection.width >= 12, selection.height >= 12 else {
            selection = nil
            return
        }
        self.selection = nil
        onFinish?(selection.integral)
    }

    override func keyDown(with event: NSEvent) {
        if event.keyCode == 53 { // Escape
            onCancel?()
        } else {
            super.keyDown(with: event)
        }
    }

    override func cancelOperation(_ sender: Any?) {
        onCancel?()
    }

    override func draw(_ dirtyRect: NSRect) {
        guard isActive else { return }
        // Dim everything but the selection.
        let dim = NSBezierPath(rect: bounds)
        if let selection {
            dim.append(NSBezierPath(roundedRect: selection, xRadius: 4, yRadius: 4))
            dim.windingRule = .evenOdd
        }
        NSColor.black.withAlphaComponent(selection == nil ? 0.12 : 0.32).setFill()
        dim.fill()
        guard let selection else { return }
        let border = NSBezierPath(roundedRect: selection.insetBy(dx: 0.5, dy: 0.5), xRadius: 4, yRadius: 4)
        border.lineWidth = 2
        NSColor.controlAccentColor.setStroke()
        border.stroke()
        // Size badge under the corner.
        let label = "\(Int(selection.width)) × \(Int(selection.height))" as NSString
        let attributes: [NSAttributedString.Key: Any] = [
            .font: NSFont.monospacedDigitSystemFont(ofSize: 10, weight: .medium),
            .foregroundColor: NSColor.white,
        ]
        let size = label.size(withAttributes: attributes)
        var badge = CGRect(x: selection.maxX - size.width - 10, y: selection.maxY + 4, width: size.width + 10, height: size.height + 4)
        if badge.maxY > bounds.maxY { badge.origin.y = selection.maxY - badge.height - 4 }
        NSColor.controlAccentColor.setFill()
        NSBezierPath(roundedRect: badge, xRadius: 4, yRadius: 4).fill()
        label.draw(at: CGPoint(x: badge.minX + 5, y: badge.minY + 2), withAttributes: attributes)
    }
}

/// Scripts run in the page (in an isolated world, so the page can't interfere).
enum ReaderScripts {
    /// Text inside the rectangle (`left`, `top`, `width`, `height` in CSS pixels, relative to
    /// the viewport), the heading trail above it and the paragraphs around it, as JSON.
    static let clipText = #"""
    const R = { l: left, t: top, r: left + width, b: top + height };
    const overlaps = (r) => r.width > 0 && r.height > 0 && r.right > R.l && r.left < R.r && r.bottom > R.t && r.top < R.b;
    const inside = (r) => {
      const x = r.left + r.width / 2, y = r.top + r.height / 2;
      return x >= R.l && x <= R.r && y >= R.t && y <= R.b;
    };
    const blockOf = (el) => {
      while (el && el !== document.body) {
        const d = getComputedStyle(el).display;
        if (d !== 'inline' && d !== 'inline-block' && d !== 'contents') return el;
        el = el.parentElement;
      }
      return document.body;
    };
    const visible = (el) => {
      const s = getComputedStyle(el);
      return s.visibility !== 'hidden' && s.display !== 'none' && s.opacity !== '0';
    };
    const range = document.createRange();
    const walker = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT, {
      acceptNode(n) {
        if (!n.nodeValue.trim()) return NodeFilter.FILTER_REJECT;
        const p = n.parentElement;
        if (!p || ['SCRIPT', 'STYLE', 'NOSCRIPT', 'TEMPLATE'].includes(p.tagName)) return NodeFilter.FILTER_REJECT;
        return NodeFilter.FILTER_ACCEPT;
      }
    });
    let text = '';
    let lastBlock = null;
    let firstBlock = null;
    while (walker.nextNode()) {
      const n = walker.currentNode;
      range.selectNodeContents(n);
      const box = range.getBoundingClientRect();
      if (!overlaps(box) || !visible(n.parentElement)) continue;
      let piece = '';
      if (box.left >= R.l && box.right <= R.r && box.top >= R.t && box.bottom <= R.b) {
        piece = n.nodeValue;
      } else {
        // Partly inside: keep the words whose centre is inside.
        const words = /\S+\s*/g;
        let m;
        while ((m = words.exec(n.nodeValue))) {
          range.setStart(n, m.index);
          range.setEnd(n, m.index + m[0].length);
          for (const r of range.getClientRects()) {
            if (inside(r)) { piece += m[0]; break; }
          }
        }
      }
      if (!piece.trim()) continue;
      const block = blockOf(n.parentElement);
      if (!firstBlock) firstBlock = block;
      if (lastBlock && block !== lastBlock) text = text.replace(/[ \t]+$/, '') + '\n';
      const pre = n.parentElement.closest('pre, code');
      text += pre ? piece : piece.replace(/\s+/g, ' ');
      lastBlock = block;
    }
    // Figures inside the clip, by their alt text and captions.
    for (const img of document.images) {
      if (img.alt && img.alt.trim() && overlaps(img.getBoundingClientRect())) text += '\n[Figure: ' + img.alt.trim() + ']';
    }

    // The heading trail above the clip.
    const stack = [];
    for (const h of document.querySelectorAll('h1, h2, h3, h4')) {
      const r = h.getBoundingClientRect();
      if (r.height === 0 || r.top > R.t + 4) continue;
      const label = h.innerText.trim().replace(/\s+/g, ' ').slice(0, 120);
      if (!label) continue;
      const level = Number(h.tagName[1]);
      while (stack.length && stack[stack.length - 1].level >= level) stack.pop();
      stack.push({ level, label });
    }
    const section = stack.map((s) => s.label).join(' › ');

    // Paragraphs just before and after the clip.
    const blocks = [...document.querySelectorAll('p, li, pre, blockquote, h1, h2, h3, h4, figcaption, dd, td')]
      .filter((el) => !el.parentElement.closest('p, li, pre, blockquote, figcaption, dd, td'));
    const before = [], after = [];
    for (const el of blocks) {
      const r = el.getBoundingClientRect();
      if (r.height === 0) continue;
      if (r.bottom <= R.t + 2) before.push(el);
      else if (r.top >= R.b - 2) after.push(el);
    }
    const clean = (el) => el.innerText.trim().replace(/\n{3,}/g, '\n\n');
    let above = '';
    for (let i = before.length - 1; i >= 0 && above.length < 2500; i--) above = clean(before[i]) + '\n' + above;
    let below = '';
    for (const el of after) { if (below.length > 1500) break; below += clean(el) + '\n'; }
    let context = '';
    if (above.trim() || below.trim()) context = above.trim() + '\n\n[… the clipped part …]\n\n' + below.trim();
    return JSON.stringify({ text: text.trim(), section, context: context.trim() });
    """#

    /// The article's text: the longest `<article>`, else `<main>`, else the body.
    static let articleText = #"""
    const articles = [...document.querySelectorAll('article')].sort((a, b) => b.innerText.length - a.innerText.length);
    const root = articles[0] || document.querySelector('main') || document.body;
    return root.innerText.replace(/\n{3,}/g, '\n\n').trim();
    """#
}
