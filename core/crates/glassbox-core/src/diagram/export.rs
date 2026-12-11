//! Export a laid-out diagram for use outside Glassbox: a standalone SVG (for docs, PRs and
//! slides) or a single HTML file that also plays the walkthrough (steps, scenarios, code
//! references) in any browser.
//!
//! The drawing follows the app's renderer closely (same palette, shapes and layout) but is
//! static: no entrance animation, packets or interaction beyond stepping in the HTML page.

use std::fmt::Write as _;

use serde_json::json;

use super::{
    ChangeMark, DiagramLayout, DiagramStep, EdgeLayout, LabelAlign, LabelStyle, NodeLayout,
    NodeShape, Point, text,
};

/// Colors for one appearance.
struct Theme {
    background: &'static str,
    surface: &'static str,
    border: &'static str,
    text: &'static str,
    muted: &'static str,
    accent: &'static str,
    dark: bool,
}

const DARK: Theme = Theme {
    background: "#16181d",
    surface: "#20242c",
    border: "#3b4250",
    text: "#e8ecf5",
    muted: "#a0a8bc",
    accent: "#5b9bff",
    dark: true,
};

const LIGHT: Theme = Theme {
    background: "#ffffff",
    surface: "#f5f6f9",
    border: "#c6ccd8",
    text: "#1f2430",
    muted: "#5b6275",
    accent: "#2563eb",
    dark: false,
};

/// The diagram palette (same names and tones as the app's).
fn palette(name: &str, dark: bool) -> Option<String> {
    let name = name.trim().to_ascii_lowercase();
    let named: &[(&str, &str, &str)] = &[
        ("blue", "#5b9bff", "#2563eb"),
        ("green", "#3dd68c", "#15803d"),
        ("orange", "#ff9f43", "#c2410c"),
        ("red", "#ff6b6b", "#dc2626"),
        ("purple", "#b18cff", "#7c3aed"),
        ("violet", "#b18cff", "#7c3aed"),
        ("teal", "#2dd4bf", "#0f766e"),
        ("cyan", "#5cd6f0", "#0e7490"),
        ("pink", "#ff7ab8", "#db2777"),
        ("yellow", "#ffd54a", "#a16207"),
        ("amber", "#ffc14d", "#b45309"),
        ("gray", "#a0a8bc", "#5b6275"),
        ("grey", "#a0a8bc", "#5b6275"),
        ("white", "#e8ecf5", "#3a4152"),
        ("black", "#a0a8bc", "#1f2430"),
    ];
    let pick = |(_, d, l): &(&str, &str, &str)| (if dark { *d } else { *l }).to_owned();
    if let Some(entry) = named.iter().find(|(n, _, _)| *n == name) {
        return Some(pick(entry));
    }
    let hex = name.strip_prefix('#').unwrap_or(&name);
    if hex.len() == 6 && hex.chars().all(|c| c.is_ascii_hexdigit()) {
        return Some(format!("#{hex}"));
    }
    // "light blue", "dark green"…
    named.iter().find(|(n, _, _)| name.contains(n)).map(pick)
}

fn change_color(change: ChangeMark, dark: bool) -> String {
    let name = match change {
        ChangeMark::Added => "green",
        ChangeMark::Removed => "red",
        ChangeMark::Changed => "orange",
    };
    palette(name, dark).unwrap_or_default()
}

fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c if c.is_control() && c != '\n' && c != '\t' => {}
            c => out.push(c),
        }
    }
    out
}

fn num(value: f64) -> String {
    let rounded = (value * 10.0).round() / 10.0;
    if rounded.fract() == 0.0 {
        format!("{}", rounded as i64)
    } else {
        format!("{rounded:.1}")
    }
}

/// Lines of text centred on `(cx, cy)`.
fn text_block(
    out: &mut String,
    lines: &[String],
    x: f64,
    cy: f64,
    line_height: f64,
    anchor: &str,
    attributes: &str,
) {
    if lines.is_empty() {
        return;
    }
    // Baselines by hand: `dominant-baseline` isn't applied to <tspan>s everywhere.
    let size: f64 = attributes
        .split("font-size=\"")
        .nth(1)
        .and_then(|rest| rest.split('"').next())
        .and_then(|value| value.parse().ok())
        .unwrap_or(13.0);
    let first = cy - line_height * (lines.len() as f64 - 1.0) / 2.0 + size * 0.36;
    let _ = write!(
        out,
        r#"<text x="{}" y="{}" text-anchor="{anchor}" {attributes}>"#,
        num(x),
        num(first)
    );
    for (i, line) in lines.iter().enumerate() {
        let dy = if i == 0 { 0.0 } else { line_height };
        let _ = write!(
            out,
            r#"<tspan x="{}" dy="{}">{}</tspan>"#,
            num(x),
            num(dy),
            escape(line)
        );
    }
    out.push_str("</text>");
}

fn wrap_to(text_value: &str, width: f64, char_width: f64, max_lines: usize) -> Vec<String> {
    let mut lines = text::wrap(text_value, (width / char_width).floor().max(4.0) as usize);
    if lines.len() > max_lines {
        lines.truncate(max_lines);
        if let Some(last) = lines.last_mut() {
            last.push('…');
        }
    }
    lines
}

/// The ids used in the SVG: `n0…`, `e0…` by position (agent ids can be anything).
struct Ids<'a> {
    layout: &'a DiagramLayout,
}

impl Ids<'_> {
    fn node(&self, id: &str) -> Option<usize> {
        self.layout.nodes.iter().position(|n| n.id == id)
    }
    fn edge(&self, id: &str) -> Option<usize> {
        self.layout.edges.iter().position(|e| e.id == id)
    }
}

fn edge_path(edge: &EdgeLayout) -> String {
    let points = &edge.points;
    let Some(first) = points.first() else {
        return String::new();
    };
    if edge.curved && points.len() >= 2 {
        let to = points[points.len() - 1];
        let (c1, c2) = curve_controls(*first, to);
        return format!(
            "M{} {} C{} {} {} {} {} {}",
            num(first.x),
            num(first.y),
            num(c1.x),
            num(c1.y),
            num(c2.x),
            num(c2.y),
            num(to.x),
            num(to.y)
        );
    }
    let mut d = format!("M{} {}", num(first.x), num(first.y));
    for p in &points[1..] {
        let _ = write!(d, " L{} {}", num(p.x), num(p.y));
    }
    d
}

/// Same S-curve as the app: bend along the longer axis.
fn curve_controls(from: Point, to: Point) -> (Point, Point) {
    if (to.x - from.x).abs() >= (to.y - from.y).abs() {
        let mid = (from.x + to.x) / 2.0;
        (Point::new(mid, from.y), Point::new(mid, to.y))
    } else {
        let mid = (from.y + to.y) / 2.0;
        (Point::new(from.x, mid), Point::new(to.x, mid))
    }
}

fn edge_color(edge: &EdgeLayout, theme: &Theme) -> String {
    edge.change
        .map(|c| change_color(c, theme.dark))
        .or_else(|| edge.color.as_deref().and_then(|c| palette(c, theme.dark)))
        .unwrap_or_else(|| theme.muted.to_owned())
}

/// A filled arrowhead at `tip`, pointing away from `from`. Drawn as a polygon rather than an
/// SVG marker so it survives every renderer (Core SVG, Keynote, Figma).
fn arrowhead(out: &mut String, from: Point, tip: Point, color: &str) {
    let (dx, dy) = (tip.x - from.x, tip.y - from.y);
    let length = (dx * dx + dy * dy).sqrt();
    if length < 0.01 {
        return;
    }
    let (ux, uy) = (dx / length, dy / length);
    let (size, half) = (9.0, 4.6);
    let base = Point::new(tip.x - ux * size, tip.y - uy * size);
    let _ = write!(
        out,
        r#"<polygon points="{},{} {},{} {},{}" fill="{color}"/>"#,
        num(tip.x),
        num(tip.y),
        num(base.x - uy * half),
        num(base.y + ux * half),
        num(base.x + uy * half),
        num(base.y - ux * half)
    );
}

/// The point an edge's last stretch comes from (for the end arrow) and leaves toward (start).
fn approach(edge: &EdgeLayout, at_end: bool) -> Option<(Point, Point)> {
    let points = &edge.points;
    let (first, last) = (*points.first()?, *points.last()?);
    if edge.curved && points.len() >= 2 {
        let (c1, c2) = curve_controls(first, last);
        return Some(if at_end { (c2, last) } else { (c1, first) });
    }
    let n = points.len();
    if n < 2 {
        return None;
    }
    Some(if at_end {
        (points[n - 2], last)
    } else {
        (points[1], first)
    })
}

fn draw_edge(out: &mut String, index: usize, edge: &EdgeLayout, theme: &Theme) {
    let color = edge_color(edge, theme);
    let dash = if edge.dashed || edge.change == Some(ChangeMark::Removed) {
        r#" stroke-dasharray="6 5""#
    } else {
        ""
    };

    let _ = write!(
        out,
        r#"<g class="edge" id="e{index}"><path d="{}" fill="none" stroke="{color}" stroke-width="1.8" stroke-linejoin="round"{dash}/>"#,
        edge_path(edge)
    );
    for (on, at_end) in [(edge.arrow_end, true), (edge.arrow_start, false)] {
        if on && let Some((from, tip)) = approach(edge, at_end) {
            arrowhead(out, from, tip, &color);
        }
    }
    if let (Some(label), Some(at)) = (&edge.label, edge.label_at) {
        let width = label.chars().count() as f64 * text::EDGE_CHAR + 10.0;
        let (x, anchor, box_x) = match edge.label_align {
            LabelAlign::Leading => (at.x + 5.0, "start", at.x),
            LabelAlign::Trailing => (at.x - 5.0, "end", at.x - width),
            LabelAlign::Center => (at.x, "middle", at.x - width / 2.0),
        };
        let _ = write!(
            out,
            r#"<rect x="{}" y="{}" width="{}" height="18" rx="5" fill="{}" opacity="0.92"/>"#,
            num(box_x),
            num(at.y - 9.0),
            num(width),
            theme.background
        );
        text_block(
            out,
            std::slice::from_ref(label),
            x,
            at.y,
            text::EDGE_LINE,
            anchor,
            &format!(
                r#"font-size="11.5" font-weight="500" fill="{}""#,
                theme.muted
            ),
        );
    }
    out.push_str("</g>");
}

fn draw_node(out: &mut String, index: usize, node: &NodeLayout, theme: &Theme) {
    let tint = node.color.as_deref().and_then(|c| palette(c, theme.dark));
    let stroke = node
        .change
        .map(|c| change_color(c, theme.dark))
        .or_else(|| tint.clone())
        .unwrap_or_else(|| theme.border.to_owned());
    let fill_color = tint.clone().unwrap_or_else(|| theme.surface.to_owned());
    let fill_opacity = if tint.is_some() { "0.16" } else { "1" };
    let (x, y, w, h) = (node.x, node.y, node.width, node.height);
    let (cx, cy) = (x + w / 2.0, y + h / 2.0);
    let mut text_color = theme.text.to_owned();
    let dash = if node.change == Some(ChangeMark::Removed) {
        r#" stroke-dasharray="5 4""#
    } else {
        ""
    };
    let _ = write!(out, r#"<g class="node" id="n{index}">"#);
    // Behind a tinted fill, an opaque base so edges don't show through.
    let base = |out: &mut String, shape: &str| {
        let _ = write!(out, r#"{shape} fill="{}"/>"#, theme.background);
    };
    let paint = format!(
        r#"fill="{fill_color}" fill-opacity="{fill_opacity}" stroke="{stroke}" stroke-width="1.6"{dash}"#
    );
    let rect = |out: &mut String, rx: f64, paint: &str| {
        let geometry = format!(
            r#"x="{}" y="{}" width="{}" height="{}" rx="{}""#,
            num(x),
            num(y),
            num(w),
            num(h),
            num(rx)
        );
        base(out, &format!("<rect {geometry}"));
        let _ = write!(out, r#"<rect {geometry} {paint}/>"#);
    };
    match node.shape {
        NodeShape::Box | NodeShape::Participant => rect(out, 10.0, &paint),
        NodeShape::Card => rect(out, 14.0, &paint),
        NodeShape::Header => rect(out, 12.0, &paint),
        NodeShape::Layer => rect(out, 8.0, &paint),
        NodeShape::Pill | NodeShape::State => rect(out, (h / 2.0).min(22.0), &paint),
        NodeShape::FinalState => {
            rect(out, (h / 2.0).min(22.0), &paint);
            let _ = write!(
                out,
                r#"<rect x="{}" y="{}" width="{}" height="{}" rx="{}" fill="none" stroke="{stroke}" stroke-width="1.2"/>"#,
                num(x + 4.0),
                num(y + 4.0),
                num(w - 8.0),
                num(h - 8.0),
                num((h / 2.0 - 4.0).min(18.0))
            );
        }
        NodeShape::Span => {
            let color = tint.clone().unwrap_or_else(|| theme.accent.to_owned());
            let _ = write!(
                out,
                r#"<rect x="{}" y="{}" width="{}" height="{}" rx="5" fill="{color}" fill-opacity="0.85"/>"#,
                num(x),
                num(y),
                num(w.max(2.0)),
                num(h)
            );
            text_color = "#ffffff".to_owned();
        }
        NodeShape::Topic => {
            let color = tint.clone().unwrap_or_else(|| theme.accent.to_owned());
            let _ = write!(
                out,
                r#"<rect x="{}" y="{}" width="{}" height="{}" rx="{}" fill="{color}"/>"#,
                num(x),
                num(y),
                num(w),
                num(h),
                num(h / 2.0)
            );
            text_color = "#ffffff".to_owned();
        }
        NodeShape::Branch => rect(out, (h / 2.0).min(18.0), &paint),
        NodeShape::Diamond | NodeShape::Event => {
            let points = format!(
                "{},{} {},{} {},{} {},{}",
                num(cx),
                num(y),
                num(x + w),
                num(cy),
                num(cx),
                num(y + h),
                num(x),
                num(cy)
            );
            if node.shape == NodeShape::Event {
                let color = tint.clone().unwrap_or_else(|| theme.accent.to_owned());
                let _ = write!(out, r#"<polygon points="{points}" fill="{color}"/>"#);
            } else {
                base(out, &format!(r#"<polygon points="{points}""#));
                let _ = write!(out, r#"<polygon points="{points}" {paint}/>"#);
            }
        }
        NodeShape::Circle => {
            let geometry = format!(
                r#"cx="{}" cy="{}" rx="{}" ry="{}""#,
                num(cx),
                num(cy),
                num(w / 2.0),
                num(h / 2.0)
            );
            base(out, &format!("<ellipse {geometry}"));
            let _ = write!(out, r#"<ellipse {geometry} {paint}/>"#);
        }
        NodeShape::Initial => {
            let _ = write!(
                out,
                r#"<circle cx="{}" cy="{}" r="{}" fill="{}"/>"#,
                num(cx),
                num(cy),
                num(w.min(h) / 2.0),
                theme.text
            );
        }
        NodeShape::Database => {
            let ry = (h / 6.0).min(10.0);
            let body = format!(
                "M{x0} {y0} A{rx} {ry} 0 0 0 {x1} {y0} L{x1} {y2} A{rx} {ry} 0 0 1 {x0} {y2} Z",
                x0 = num(x),
                x1 = num(x + w),
                y0 = num(y + ry),
                y2 = num(y + h - ry),
                rx = num(w / 2.0),
                ry = num(ry)
            );
            base(out, &format!(r#"<path d="{body}""#));
            let _ = write!(out, r#"<path d="{body}" {paint}/>"#);
            let _ = write!(
                out,
                r#"<ellipse cx="{}" cy="{}" rx="{}" ry="{}" {paint}/>"#,
                num(cx),
                num(y + ry),
                num(w / 2.0),
                num(ry)
            );
        }
    }

    // Text.
    if !node.compact && !matches!(node.shape, NodeShape::Initial | NodeShape::Event) {
        // Keyword weights: Core SVG (NSImage, Quick Look) ignores numeric ones.
        let weight = "bold";
        let size = match node.shape {
            NodeShape::Topic | NodeShape::Header => 15.0,
            _ => 13.0,
        };
        let inset = match node.shape {
            NodeShape::Diamond => w * 0.22,
            NodeShape::Layer => 16.0,
            _ => 10.0,
        };
        let detail_room = h >= 54.0 && !matches!(node.shape, NodeShape::Span | NodeShape::Diamond);
        let label_lines = wrap_to(&node.label, w - inset * 2.0, text::LABEL_CHAR, 3);
        let detail_lines = node
            .detail
            .as_deref()
            .filter(|_| detail_room)
            .map(|d| wrap_to(d, w - inset * 2.0, text::DETAIL_CHAR, 2))
            .unwrap_or_default();
        let label_height = label_lines.len() as f64 * text::LABEL_LINE;
        let detail_height = detail_lines.len() as f64 * text::DETAIL_LINE;
        let total = label_height
            + if detail_lines.is_empty() {
                0.0
            } else {
                3.0 + detail_height
            };
        let top = cy - total / 2.0;
        let (tx, anchor) = if node.shape == NodeShape::Layer {
            (x + inset, "start")
        } else {
            (cx, "middle")
        };
        text_block(
            out,
            &label_lines,
            tx,
            top + label_height / 2.0,
            text::LABEL_LINE,
            anchor,
            &format!(r#"font-size="{size}" font-weight="{weight}" fill="{text_color}""#),
        );
        text_block(
            out,
            &detail_lines,
            tx,
            top + label_height + 3.0 + detail_height / 2.0,
            text::DETAIL_LINE,
            anchor,
            &format!(r#"font-size="11.5" fill="{}""#, theme.muted),
        );
    }
    if let Some(header) = &node.header {
        let width = header.chars().count() as f64 * 7.0 + 16.0;
        let _ = write!(
            out,
            r#"<rect x="{}" y="{}" width="{}" height="20" rx="6" fill="{stroke}" fill-opacity="0.22"/>"#,
            num(x + w - width - 12.0),
            num(cy - 10.0),
            num(width)
        );
        text_block(
            out,
            std::slice::from_ref(header),
            x + w - width / 2.0 - 12.0,
            cy,
            15.0,
            "middle",
            &format!(
                r#"font-size="11" font-weight="bold" font-family="ui-monospace, Menlo, monospace" fill="{}""#,
                theme.text
            ),
        );
    }
    if let Some(change) = node.change {
        let mark = match change {
            ChangeMark::Added => "+",
            ChangeMark::Removed => "−",
            ChangeMark::Changed => "~",
        };
        let _ = write!(
            out,
            r#"<circle cx="{}" cy="{}" r="8" fill="{stroke}"/>"#,
            num(x + w - 2.0),
            num(y + 2.0)
        );
        text_block(
            out,
            &[mark.to_owned()],
            x + w - 2.0,
            y + 2.5,
            12.0,
            "middle",
            r##"font-size="12" font-weight="bold" fill="#ffffff""##,
        );
    }
    out.push_str("</g>");
}

const TITLE_HEIGHT: f64 = 44.0;
const CAPTION_HEIGHT: f64 = 30.0;

/// The diagram as a standalone SVG document.
pub fn svg(layout: &DiagramLayout, dark: bool) -> String {
    svg_with(layout, if dark { &DARK } else { &LIGHT }, true)
}

fn svg_with(layout: &DiagramLayout, theme: &Theme, standalone: bool) -> String {
    let top = if layout.title.is_some() {
        TITLE_HEIGHT
    } else {
        0.0
    };
    let bottom = if layout.caption.is_some() {
        CAPTION_HEIGHT
    } else {
        0.0
    };
    let (width, height) = (layout.width, layout.height + top + bottom);
    let mut out = String::new();
    if standalone {
        out.push_str(r#"<?xml version="1.0" encoding="UTF-8"?>"#);
        out.push('\n');
    }
    let _ = write!(
        out,
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {w} {h}" width="{w}" height="{h}" font-family="-apple-system, BlinkMacSystemFont, 'Segoe UI', Helvetica, Arial, sans-serif" role="img">"#,
        w = num(width),
        h = num(height)
    );
    let _ = write!(
        out,
        "<title>{}</title>",
        escape(layout.title.as_deref().unwrap_or("Diagram"))
    );
    let _ = write!(
        out,
        r#"<rect width="100%" height="100%" fill="{}"/>"#,
        theme.background
    );
    if let Some(title) = &layout.title {
        text_block(
            &mut out,
            std::slice::from_ref(title),
            24.0,
            TITLE_HEIGHT / 2.0 + 4.0,
            20.0,
            "start",
            &format!(r#"font-size="17" font-weight="bold" fill="{}""#, theme.text),
        );
    }
    let _ = write!(out, r#"<g transform="translate(0 {})">"#, num(top));

    for group in &layout.groups {
        let color = group
            .color
            .as_deref()
            .and_then(|c| palette(c, theme.dark))
            .unwrap_or_else(|| theme.border.to_owned());
        let _ = write!(
            out,
            r#"<rect x="{}" y="{}" width="{}" height="{}" rx="14" fill="{color}" fill-opacity="0.05" stroke="{color}" stroke-dasharray="5 5"/>"#,
            num(group.x),
            num(group.y),
            num(group.width),
            num(group.height)
        );
        if let Some(label) = &group.label {
            text_block(
                &mut out,
                &[label.to_uppercase()],
                group.x + 12.0,
                group.y + 14.0,
                14.0,
                "start",
                &format!(
                    r#"font-size="10.5" font-weight="bold" letter-spacing="0.6" fill="{}""#,
                    theme.muted
                ),
            );
        }
    }
    if let Some(axis) = &layout.axis {
        let _ = write!(
            out,
            r#"<line x1="{}" y1="{}" x2="{}" y2="{}" stroke="{}" stroke-width="1.2"/>"#,
            num(axis.x0),
            num(axis.bottom),
            num(axis.x1),
            num(axis.bottom),
            theme.border
        );
    }
    for guide in &layout.guides {
        let points: Vec<String> = guide
            .points
            .iter()
            .map(|p| format!("{},{}", num(p.x), num(p.y)))
            .collect();
        let _ = write!(
            out,
            r#"<polyline points="{}" fill="none" stroke="{}" stroke-width="1.2"{}/>"#,
            points.join(" "),
            theme.border,
            if guide.dashed {
                r#" stroke-dasharray="4 5""#
            } else {
                ""
            }
        );
    }
    for label in &layout.labels {
        let anchor = match label.align {
            LabelAlign::Leading => "start",
            LabelAlign::Trailing => "end",
            LabelAlign::Center => "middle",
        };
        let style = match label.style {
            LabelStyle::Tick => format!(r#"font-size="11" fill="{}""#, theme.muted),
            LabelStyle::Lane => {
                format!(r#"font-size="12" font-weight="bold" fill="{}""#, theme.text)
            }
            LabelStyle::Note => format!(r#"font-size="11.5" fill="{}""#, theme.muted),
        };
        text_block(
            &mut out,
            std::slice::from_ref(&label.text),
            label.at.x,
            label.at.y,
            14.0,
            anchor,
            &style,
        );
    }
    for (index, edge) in layout.edges.iter().enumerate() {
        draw_edge(&mut out, index, edge, theme);
    }
    for (index, node) in layout.nodes.iter().enumerate() {
        draw_node(&mut out, index, node, theme);
    }
    out.push_str("</g>");
    if let Some(caption) = &layout.caption {
        text_block(
            &mut out,
            std::slice::from_ref(caption),
            24.0,
            top + layout.height + CAPTION_HEIGHT / 2.0 - 4.0,
            16.0,
            "start",
            &format!(r#"font-size="12" fill="{}""#, theme.muted),
        );
    }
    out.push_str("</svg>");
    out
}

fn steps_json(ids: &Ids<'_>, steps: &[DiagramStep]) -> serde_json::Value {
    steps
        .iter()
        .map(|step| {
            let code = step.code.as_ref().map(|c| {
                let mut text = c.path.clone();
                if let Some(start) = c.start_line {
                    text.push_str(&format!(":{start}"));
                    if let Some(end) = c.end_line.filter(|e| *e != start) {
                        text.push_str(&format!("–{end}"));
                    }
                }
                if let Some(revision) = &c.revision {
                    text.push_str(&format!(" @ {}", &revision[..revision.len().min(7)]));
                }
                text
            });
            json!({
                "title": step.title,
                "detail": step.detail,
                "nodes": step.nodes.iter().filter_map(|n| ids.node(n)).collect::<Vec<_>>(),
                "edges": step.edges.iter().filter_map(|e| ids.edge(e)).collect::<Vec<_>>(),
                "code": code,
                "payload": step.payload,
                "result": step.result,
            })
        })
        .collect()
}

/// A single self-contained HTML page: the diagram plus its walkthrough (step list, play,
/// previous/next, arrow keys, scenarios), following the system's light/dark appearance.
pub fn html(layout: &DiagramLayout) -> String {
    let ids = Ids { layout };
    let mut walkthroughs = Vec::new();
    if layout.scenarios.is_empty() {
        walkthroughs.push(json!({ "name": "Walkthrough", "detail": null, "steps": steps_json(&ids, &layout.steps) }));
    } else {
        for scenario in &layout.scenarios {
            walkthroughs.push(json!({
                "name": scenario.name,
                "detail": scenario.detail,
                "steps": steps_json(&ids, &scenario.steps),
            }));
        }
    }
    // `</` can't appear inside a <script> element.
    let data = serde_json::to_string(&walkthroughs)
        .unwrap_or_else(|_| "[]".into())
        .replace("</", "<\\/");
    let title = escape(layout.title.as_deref().unwrap_or("Diagram"));
    let caption = layout
        .caption
        .as_deref()
        .map(|c| format!("<p class=\"caption\">{}</p>", escape(c)))
        .unwrap_or_default();
    let mut untitled = layout.clone();
    untitled.title = None;
    untitled.caption = None;
    let light = svg_with(&untitled, &LIGHT, false);
    let dark = svg_with(&untitled, &DARK, false);
    format!(
        r##"<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta name="generator" content="Glassbox">
<title>{title}</title>
<style>
  :root {{ color-scheme: light dark; --bg: {lbg}; --surface: {lsurface}; --border: {lborder}; --text: {ltext}; --muted: {lmuted}; --accent: {laccent}; }}
  @media (prefers-color-scheme: dark) {{ :root {{ --bg: {dbg}; --surface: {dsurface}; --border: {dborder}; --text: {dtext}; --muted: {dmuted}; --accent: {daccent}; }} }}
  * {{ box-sizing: border-box; }}
  body {{ margin: 0; background: var(--bg); color: var(--text); font: 14px/1.5 -apple-system, BlinkMacSystemFont, "Segoe UI", Helvetica, Arial, sans-serif; }}
  main {{ display: grid; grid-template-columns: minmax(0, 1fr) 340px; gap: 20px; padding: 24px; min-height: 100vh; }}
  @media (max-width: 900px) {{ main {{ grid-template-columns: 1fr; }} }}
  h1 {{ font-size: 20px; margin: 0 0 4px; }}
  .caption {{ color: var(--muted); margin: 0 0 12px; }}
  .figure {{ overflow: auto; border: 1px solid var(--border); border-radius: 14px; background: var(--bg); }}
  .figure svg {{ display: block; max-width: 100%; height: auto; margin: 0 auto; }}
  .figure .light {{ display: block; }} .figure .dark {{ display: none; }}
  @media (prefers-color-scheme: dark) {{ .figure .light {{ display: none; }} .figure .dark {{ display: block; }} }}
  .node, .edge {{ transition: opacity .25s; }}
  .playing .node:not(.on), .playing .edge:not(.on) {{ opacity: .22; }}
  .edge.on path {{ stroke: var(--accent); stroke-width: 2.6; stroke-dasharray: 7 5; animation: flow .7s linear infinite; }}
  .node.on {{ filter: drop-shadow(0 0 5px var(--accent)) drop-shadow(0 0 1px var(--accent)); }}
  @keyframes flow {{ to {{ stroke-dashoffset: -24; }} }}
  aside {{ display: flex; flex-direction: column; gap: 12px; }}
  .controls {{ display: flex; gap: 8px; align-items: center; flex-wrap: wrap; }}
  button, select {{ font: inherit; color: var(--text); background: var(--surface); border: 1px solid var(--border); border-radius: 8px; padding: 5px 12px; cursor: pointer; }}
  button.primary {{ background: var(--accent); border-color: var(--accent); color: #fff; }}
  .counter {{ color: var(--muted); margin-left: auto; font-variant-numeric: tabular-nums; }}
  ol {{ list-style: none; margin: 0; padding: 0; display: flex; flex-direction: column; gap: 6px; }}
  li {{ border: 1px solid var(--border); border-radius: 10px; padding: 8px 10px; cursor: pointer; background: var(--surface); }}
  li.active {{ border-color: var(--accent); box-shadow: 0 0 0 1px var(--accent); }}
  li .n {{ color: var(--muted); font-variant-numeric: tabular-nums; margin-right: 6px; }}
  li .t {{ font-weight: 600; }}
  li .d {{ color: var(--muted); margin-top: 3px; }}
  li code {{ display: inline-block; margin-top: 4px; font: 12px ui-monospace, Menlo, monospace; color: var(--accent); }}
  li .p {{ margin-top: 4px; font: 12px ui-monospace, Menlo, monospace; color: var(--muted); }}
  footer {{ color: var(--muted); font-size: 12px; margin-top: auto; }}
</style>
</head>
<body>
<main>
  <section>
    <h1>{title}</h1>
    {caption}
    <div class="figure" id="figure"><div class="light">{light}</div><div class="dark">{dark}</div></div>
  </section>
  <aside>
    <div class="controls">
      <select id="scenario" aria-label="Scenario"></select>
      <button id="prev" aria-label="Previous step">◀</button>
      <button id="play" class="primary">Play</button>
      <button id="next" aria-label="Next step">▶</button>
      <span class="counter" id="counter"></span>
    </div>
    <p class="caption" id="scenario-detail"></p>
    <ol id="steps"></ol>
    <footer>Made with Glassbox · ←/→ to step, space to play</footer>
  </aside>
</main>
<script>
const walkthroughs = {data};
let walk = 0, index = -1, timer = null;
const $ = (id) => document.getElementById(id);
const figure = $("figure"), list = $("steps"), picker = $("scenario");
walkthroughs.forEach((w, i) => picker.add(new Option(w.name, i)));
picker.hidden = walkthroughs.length < 2;
picker.onchange = () => {{ walk = +picker.value; stop(); render(); show(-1); }};
function steps() {{ return walkthroughs[walk].steps; }}
function el(tag, cls, text) {{ const e = document.createElement(tag); if (cls) e.className = cls; if (text) e.textContent = text; return e; }}
function render() {{
  $("scenario-detail").textContent = walkthroughs[walk].detail || "";
  list.replaceChildren(...steps().map((s, i) => {{
    const li = el("li");
    const head = el("div"); head.append(el("span", "n", (i + 1) + "."), el("span", "t", s.title)); li.append(head);
    if (s.detail) li.append(el("div", "d", s.detail));
    if (s.payload) li.append(el("div", "p", s.payload + (s.result ? " → " + s.result : "")));
    if (s.code) li.append(el("code", null, s.code));
    li.onclick = () => {{ stop(); show(i === index ? -1 : i); }};
    return li;
  }}));
  $("play").disabled = steps().length === 0;
}}
function show(i) {{
  index = i;
  figure.classList.toggle("playing", i >= 0);
  figure.querySelectorAll(".on").forEach((e) => e.classList.remove("on"));
  const step = steps()[i];
  if (step) {{
    figure.querySelectorAll("svg").forEach((svg) => {{
      step.nodes.forEach((n) => svg.querySelector("#n" + n)?.classList.add("on"));
      step.edges.forEach((e) => svg.querySelector("#e" + e)?.classList.add("on"));
    }});
  }}
  [...list.children].forEach((li, k) => li.classList.toggle("active", k === i));
  list.children[i]?.scrollIntoView({{ block: "nearest", behavior: "smooth" }});
  $("counter").textContent = steps().length ? (i >= 0 ? (i + 1) + " / " + steps().length : steps().length + " steps") : "";
}}
function stop() {{ clearInterval(timer); timer = null; $("play").textContent = "Play"; }}
function play() {{
  if (timer) return stop();
  if (index >= steps().length - 1) show(-1);
  $("play").textContent = "Pause";
  show(index + 1);
  timer = setInterval(() => index >= steps().length - 1 ? stop() : show(index + 1), 2200);
}}
$("play").onclick = play;
$("prev").onclick = () => {{ stop(); show(Math.max(-1, index - 1)); }};
$("next").onclick = () => {{ stop(); show(Math.min(steps().length - 1, index + 1)); }};
document.addEventListener("keydown", (e) => {{
  if (e.target.tagName === "SELECT") return;
  if (e.key === "ArrowRight") $("next").click();
  else if (e.key === "ArrowLeft") $("prev").click();
  else if (e.key === " ") {{ e.preventDefault(); play(); }}
  else if (e.key === "Escape") {{ stop(); show(-1); }}
}});
render(); show(-1);
</script>
</body>
</html>
"##,
        lbg = LIGHT.background,
        lsurface = LIGHT.surface,
        lborder = LIGHT.border,
        ltext = LIGHT.text,
        lmuted = LIGHT.muted,
        laccent = LIGHT.accent,
        dbg = DARK.background,
        dsurface = DARK.surface,
        dborder = DARK.border,
        dtext = DARK.text,
        dmuted = DARK.muted,
        daccent = DARK.accent,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const SOURCE: &str = r#"{"title": "Login <flow>", "caption": "How a & b talk",
        "nodes": [{"id": "client", "label": "Client"}, {"id": "api", "label": "API", "color": "blue"},
                  {"id": "db", "label": "Users", "shape": "database"}, {"id": "ok", "label": "Valid?", "shape": "diamond"}],
        "edges": ["client -> api: POST /login", "api -> db", "db -> ok"],
        "steps": [{"title": "Send </script> creds", "edges": ["client->api"], "code": "src/auth.rs:3-9"}]}"#;

    #[test]
    fn svg_is_well_formed_and_escaped() {
        let layout = super::super::layout(SOURCE).unwrap();
        let image = svg(&layout, true);
        assert!(image.starts_with("<?xml"));
        assert!(image.ends_with("</svg>"));
        assert!(image.contains("Login &lt;flow&gt;"));
        assert!(image.contains("How a &amp; b talk"));
        assert!(image.contains(r#"id="n3""#) && image.contains(r#"id="e2""#));
        assert!(image.contains("POST /login"));
        assert!(image.contains("#5b9bff"), "palette colors carry over");
        // Every element that opens closes.
        for tag in ["<g", "<text", "<svg"] {
            let open = image.matches(tag).count();
            let close = image.matches(&format!("</{}", &tag[1..])).count();
            assert_eq!(open, close, "{tag}");
        }
        assert!(svg(&layout, false).contains("#2563eb"));
    }

    #[test]
    fn html_embeds_both_appearances_and_the_walkthrough() {
        let layout = super::super::layout(SOURCE).unwrap();
        let page = html(&layout);
        assert!(page.starts_with("<!DOCTYPE html>"));
        assert_eq!(page.matches("<svg").count(), 2);
        assert!(page.contains("src/auth.rs:3–9"));
        // The step title can't end the script early.
        assert!(page.contains(r"Send <\/script> creds"));
        assert_eq!(page.matches("</script>").count(), 1);
        assert!(page.contains(r#""edges":[0]"#));
    }

    #[test]
    fn every_kind_exports() {
        for source in [
            r#"{"layout": "state", "initial": "a", "nodes": ["a", {"id": "b", "final": true}], "edges": ["a -> b: go"]}"#,
            r#"{"layout": "layers", "nodes": [{"id": "app", "header": "HTTP"}, "tcp"]}"#,
            r#"{"layout": "timeline", "unit": "ms", "nodes": [{"id": "a", "start": 0, "end": 10}, {"id": "b", "start": 5}]}"#,
            r#"{"layout": "mindmap", "nodes": ["R", "A", "B"], "edges": ["R -> A", "R -> B"]}"#,
            r#"{"layout": "sequence", "nodes": ["A", "B"], "edges": ["A -> B: hi"]}"#,
            r#"{"layout": "cards", "nodes": ["Topic", {"id": "x", "detail": "y"}]}"#,
            r#"{"before": {"nodes": ["A"]}, "after": {"nodes": ["A", "B"], "edges": ["A -> B"]}}"#,
        ] {
            let layout = super::super::layout(source).unwrap();
            let image = svg(&layout, false);
            assert!(image.contains("<g class=\"node\""), "{source}");
            assert!(html(&layout).contains("const walkthroughs"));
        }
    }
}
