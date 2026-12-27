//! Deterministic label wrapping.
//!
//! The canvas has no font engine. It takes every character for one of two
//! widths, breaks lines where Unicode allows it, cuts words that are longer
//! than a line, and ends with an ellipsis when the text does not fit. The
//! estimate is the same on every machine, so the screen, the SVG, and the PDF
//! break lines in the same places (P4).

use unicode_linebreak::linebreaks;

/// Average glyph advance as a fraction of the font size, for a typical
/// proportional UI font. Slightly generous, so text rarely overflows.
pub const AVERAGE_ADVANCE: f32 = 0.55;

/// [`AVERAGE_ADVANCE`] in hundredths, so that sums are exact.
const NARROW: usize = 55;

/// The advance of `c` in hundredths of the font size: Chinese, Japanese and
/// Korean characters and pictures fill a square.
fn advance(c: char) -> usize {
    match c {
        '\u{1100}'..='\u{115f}'
        | '\u{2e80}'..='\u{a4cf}'
        | '\u{ac00}'..='\u{d7a3}'
        | '\u{f900}'..='\u{faff}'
        | '\u{fe30}'..='\u{fe6f}'
        | '\u{ff00}'..='\u{ff60}'
        | '\u{ffe0}'..='\u{ffe6}'
        | '\u{1f300}'..='\u{1faff}'
        | '\u{20000}'..='\u{3fffd}' => 100,
        _ => NARROW,
    }
}

fn units(text: &str) -> usize {
    text.chars().map(advance).sum()
}

/// The estimated width of `text` in pixels at `size` pixels.
///
/// ```
/// use aegis_canvas::text::width;
/// assert_eq!(width("鍵", 13.0), 13.0);
/// ```
#[must_use]
pub fn width(text: &str, size: f32) -> f32 {
    #[allow(clippy::cast_precision_loss)]
    let units = units(text) as f32;
    units / 100.0 * size
}

/// How many characters of average width and `size` pixels fit in `width`
/// pixels.
///
/// ```
/// use aegis_canvas::text::chars_that_fit;
/// assert_eq!(chars_that_fit(184.0, 13.0), 25);
/// ```
#[must_use]
pub fn chars_that_fit(width: f32, size: f32) -> usize {
    if width <= 0.0 || size <= 0.0 {
        return 0;
    }
    // Truncation is the intent: whole characters only.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let n = (width / (size * AVERAGE_ADVANCE)).floor() as usize;
    n
}

/// Wraps `text` into at most `max_lines` lines, each as wide as `max_chars`
/// average characters. If text remains, the last line ends with `…`.
///
/// A line ends at a space or where Unicode allows it, for example between
/// two Japanese characters but not before a `。`; what is longer than a
/// whole line is cut. Runs of whitespace collapse to one space.
///
/// Time O(len(text)); space O(output).
///
/// ```
/// use aegis_canvas::text::wrap;
/// assert_eq!(wrap("Relay the key fob signal", 12, 2), vec!["Relay the", "key fob…"]);
/// assert_eq!(wrap("short", 12, 2), vec!["short"]);
/// ```
#[must_use]
pub fn wrap(text: &str, max_chars: usize, max_lines: usize) -> Vec<String> {
    if max_chars == 0 || max_lines == 0 {
        return Vec::new();
    }
    let max = max_chars * NARROW;
    let mut lines: Vec<String> = Vec::new();
    let (mut line, mut used) = (String::new(), 0);
    let mut from = 0;
    let mut truncated = false;
    'text: for (to, _) in linebreaks(text) {
        let part = text.get(from..to).unwrap_or_default();
        from = to;
        if used + units(part.trim_end()) > max && !line.is_empty() {
            lines.push(std::mem::take(&mut line));
            used = 0;
        }
        for c in part.chars() {
            let c = if c.is_whitespace() { ' ' } else { c };
            if c == ' ' && (line.is_empty() || line.ends_with(' ')) {
                continue;
            }
            if c != ' ' && used + advance(c) > max && !line.is_empty() {
                lines.push(std::mem::take(&mut line));
                used = 0;
            }
            if lines.len() >= max_lines {
                truncated = c != ' ';
                break 'text;
            }
            line.push(c);
            used += advance(c);
        }
    }
    if !line.is_empty() {
        lines.push(line);
    }
    for line in &mut lines {
        line.truncate(line.trim_end().len());
    }
    if truncated && let Some(last) = lines.last_mut() {
        while units(last) + NARROW > max && last.pop().is_some() {}
        last.push('…');
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_text_stays_on_one_line() {
        assert_eq!(wrap("Open door", 20, 2), vec!["Open door"]);
        assert_eq!(wrap("", 20, 2), Vec::<String>::new());
        assert_eq!(wrap("   ", 20, 2), Vec::<String>::new());
    }

    #[test]
    fn wraps_on_spaces_and_collapses_whitespace() {
        assert_eq!(wrap("a  b\tc\nd", 3, 5), vec!["a b", "c d"]);
        assert_eq!(wrap("alpha beta gamma", 10, 3), vec!["alpha beta", "gamma"]);
    }

    #[test]
    fn long_words_are_broken_and_the_end_gets_an_ellipsis() {
        assert_eq!(wrap("abcdefghij", 4, 5), vec!["abcd", "efgh", "ij"]);
        assert_eq!(wrap("abcdefghij", 4, 2), vec!["abcd", "efg…"]);
        assert_eq!(wrap("one two three four", 7, 2), vec!["one two", "three…"]);
    }

    #[test]
    fn every_line_respects_the_limits() {
        let text = "Exploit the diagnostic interface over CAN to reflash the gateway firmware";
        for max_chars in 1..40 {
            for max_lines in 1..5 {
                let lines = wrap(text, max_chars, max_lines);
                assert!(lines.len() <= max_lines);
                assert!(
                    lines.iter().all(|l| l.chars().count() <= max_chars),
                    "{max_chars}/{max_lines}: {lines:?}"
                );
            }
        }
    }

    #[test]
    fn multibyte_text_is_counted_in_characters() {
        assert_eq!(wrap("ÄÖÜß ÄÖÜß", 4, 2), vec!["ÄÖÜß", "ÄÖÜß"]);
    }

    #[test]
    fn japanese_takes_its_real_width_and_breaks_by_its_rules() {
        assert_eq!(wrap("日本語のテキスト", 8, 2), ["日本語の", "テキスト"]);
        assert_eq!(wrap("日本語のテキストです", 8, 2), ["日本語の", "テキス…"]);
        // `。` does not begin a line, and a Latin word stays whole.
        assert_eq!(wrap("鍵を守る。次", 8, 2), ["鍵を守", "る。次"]);
        assert_eq!(wrap("展示室のWi-Fi網", 12, 2), ["展示室のWi-", "Fi網"]);
        for max_chars in 2..40 {
            for line in wrap("来館者用Wi-Fiから「展示室」に、到達する。", max_chars, 3)
            {
                assert!(width(&line, 1.0) <= max_chars as f32 * AVERAGE_ADVANCE + 0.001);
            }
        }
    }

    #[test]
    fn degenerate_limits_give_nothing() {
        assert!(wrap("x", 0, 2).is_empty());
        assert!(wrap("x", 5, 0).is_empty());
        assert_eq!(chars_that_fit(0.0, 13.0), 0);
        assert_eq!(chars_that_fit(100.0, 0.0), 0);
    }
}
