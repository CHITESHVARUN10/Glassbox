//! Text size estimates for layout.
//!
//! The renderer uses the system font, so exact metrics live on the Swift side. These averages are
//! deliberately a little generous; the renderer wraps and, if needed, scales text down to fit the
//! frames computed here.

/// Average advance per character, in points.
pub(crate) const LABEL_CHAR: f64 = 7.4; // 13 pt semibold
pub(crate) const DETAIL_CHAR: f64 = 6.3; // 11.5 pt regular
pub(crate) const HEADER_CHAR: f64 = 8.6; // 15 pt semibold
pub(crate) const EDGE_CHAR: f64 = 6.6; // 11.5 pt medium

pub(crate) const LABEL_LINE: f64 = 17.0;
pub(crate) const DETAIL_LINE: f64 = 15.0;
pub(crate) const HEADER_LINE: f64 = 20.0;
pub(crate) const EDGE_LINE: f64 = 15.0;

fn char_count(s: &str) -> usize {
    s.chars().count()
}

/// Greedy word wrap to at most `max_chars` per line (long words are split).
pub(crate) fn wrap(text: &str, max_chars: usize) -> Vec<String> {
    let max_chars = max_chars.max(4);
    let mut lines = Vec::new();
    for paragraph in text.split('\n') {
        let mut line = String::new();
        for word in paragraph.split_whitespace() {
            let mut word = word.to_owned();
            while char_count(&word) > max_chars {
                if !line.is_empty() {
                    lines.push(std::mem::take(&mut line));
                }
                let head: String = word.chars().take(max_chars).collect();
                word = word.chars().skip(max_chars).collect();
                lines.push(head);
            }
            if line.is_empty() {
                line = word;
            } else if char_count(&line) + 1 + char_count(&word) <= max_chars {
                line.push(' ');
                line.push_str(&word);
            } else {
                lines.push(std::mem::replace(&mut line, word));
            }
        }
        if !line.is_empty() || lines.is_empty() {
            lines.push(line);
        }
    }
    lines
}

/// Width and line count of `text` wrapped to `max_width`.
pub(crate) fn block(text: &str, char_width: f64, max_width: f64) -> (f64, usize) {
    let lines = wrap(text, (max_width / char_width).floor() as usize);
    let widest = lines.iter().map(|l| char_count(l)).max().unwrap_or(0);
    (widest as f64 * char_width, lines.len())
}

/// Size of an edge label (single line up to ~28 characters, then wrapped).
pub(crate) fn edge_label_size(label: &str) -> (f64, f64) {
    let (w, lines) = block(label, EDGE_CHAR, 190.0);
    (w + 8.0, lines as f64 * EDGE_LINE + 4.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wraps_words_and_splits_long_ones() {
        assert_eq!(
            wrap("select best applicable action", 12),
            ["select best", "applicable", "action"]
        );
        assert_eq!(wrap("abcdefghij", 4), ["abcd", "efgh", "ij"]);
        assert_eq!(wrap("", 10), [""]);
    }
}
