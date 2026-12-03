//! Bounded, local English spelling checks for Markdown prose.

use std::collections::HashSet;
use std::io::Read;

const MAX_DICTIONARY_BYTES: usize = 8 * 1024 * 1024;
const MAX_LINES: usize = 300_000;
const MAX_LINE_BYTES: usize = 96;
/// Largest Markdown draft eligible for a spelling check, in bytes.
pub const MAX_DRAFT_BYTES: usize = 64 * 1024;
const MAX_RESULTS: usize = 30;

/// A dictionary could not be used for a spelling check.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpellError {
    /// Missing, unreadable, invalid, empty, or above the dictionary limits.
    Unavailable,
}

/// A dictionary of lowercase ASCII English words.
#[derive(Debug)]
pub struct WordList(HashSet<String>);

fn english_word(word: &str) -> bool {
    word.split('\'')
        .all(|part| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_alphabetic()))
}

impl WordList {
    /// Read a bounded UTF-8 word list with one word per line.
    ///
    /// # Errors
    ///
    /// Returns unavailable on I/O failure, invalid UTF-8, a dictionary limit
    /// violation, or if there are no usable English entries.
    pub fn read(reader: impl Read) -> Result<Self, SpellError> {
        let mut bytes = Vec::new();
        reader
            .take(MAX_DICTIONARY_BYTES as u64 + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| SpellError::Unavailable)?;
        if bytes.len() > MAX_DICTIONARY_BYTES {
            return Err(SpellError::Unavailable);
        }
        let text = std::str::from_utf8(&bytes).map_err(|_| SpellError::Unavailable)?;
        let mut words = HashSet::new();
        for (index, line) in text.lines().enumerate() {
            if index >= MAX_LINES || line.len() > MAX_LINE_BYTES {
                return Err(SpellError::Unavailable);
            }
            if english_word(line) {
                words.insert(line.to_ascii_lowercase());
            }
        }
        if words.is_empty() {
            return Err(SpellError::Unavailable);
        }
        Ok(Self(words))
    }

    /// Find up to 30 distinct unknown words in first-occurrence order.
    /// Drafts larger than the byte limit are skipped in their entirety.
    #[must_use]
    pub fn unknown_words(&self, markdown: &str) -> Vec<String> {
        let mut results = Vec::new();
        if markdown.len() > MAX_DRAFT_BYTES {
            return results;
        }
        let mut fence = None;
        let mut seen = HashSet::new();
        for line in markdown.lines() {
            let line = without_block_quotes(line);
            let trimmed = line.trim_start();
            if let Some((marker, width)) = fence {
                let run = trimmed.bytes().take_while(|&byte| byte == marker).count();
                if run >= width && trimmed[run..].trim().is_empty() {
                    fence = None;
                }
                continue;
            }
            if line.starts_with("    ") || line.trim_start_matches(' ').starts_with('\t') {
                continue;
            }
            let trimmed = without_list_marker(trimmed);
            if let Some(marker @ (b'`' | b'~')) = trimmed.bytes().next() {
                let width = trimmed.bytes().take_while(|&byte| byte == marker).count();
                if width >= 3 && (marker == b'~' || !trimmed[width..].contains('`')) {
                    fence = Some((marker, width));
                    continue;
                }
            }
            let lower = trimmed.to_ascii_lowercase();
            if trimmed.contains(['`', '<', '[', '@'])
                || trimmed.contains("://")
                || lower.contains("www.")
                || lower.contains("aegis:")
            {
                continue;
            }
            for token in trimmed.split(|ch: char| {
                !(ch.is_alphanumeric() || matches!(ch, '_' | '\'' | '’' | '\u{0300}'..='\u{036f}'))
            }) {
                let token = token.trim_matches(['\'', '_']);
                if !english_word(token) {
                    continue;
                }
                let folded = token.to_ascii_lowercase();
                if !self.0.contains(&folded) && seen.insert(folded) {
                    results.push(token.to_owned());
                    if results.len() == MAX_RESULTS {
                        return results;
                    }
                }
            }
        }
        results
    }
}

fn without_block_quotes(mut line: &str) -> &str {
    while let Some(quoted) = line.trim_start_matches(' ').strip_prefix('>') {
        line = quoted.strip_prefix(' ').unwrap_or(quoted);
    }
    line
}

fn without_list_marker(line: &str) -> &str {
    let digits = line.bytes().take_while(u8::is_ascii_digit).count();
    let marker = if digits == 0 { line } else { &line[digits..] };
    let rest = if digits == 0 {
        marker.strip_prefix(['-', '+', '*'])
    } else {
        marker.strip_prefix(['.', ')'])
    };
    rest.filter(|rest| rest.starts_with([' ', '\t']))
        .map_or(line, str::trim_start)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checks_prose_in_order_and_preserves_first_spelling() {
        let dictionary =
            WordList::read("Known\r\ncan't\r\ncafé\r\n".as_bytes()).expect("word list");
        assert_eq!(
            dictionary.unknown_words("Known _Mispell_ mistkae MISPell, can't.\ncafé cafe\u{0301} caféword w0rd 日本語word."),
            ["Mispell", "mistkae"]
        );
    }

    #[test]
    fn skips_markdown_with_code_links_html_urls_and_mentions() {
        let dictionary = WordList::read(&b"known\n"[..]).expect("word list");
        let markdown = concat!(
            "outside\n",
            "````rust\ninside\n```\nstillinside\n````\n",
            "> ~~~\n> inquote\n> ~~~\n",
            "- ```\n  inlist\n  ```\n",
            "    indented\n\ttabbed\n",
            "inline `code`\n",
            "html <span>text</span>\n",
            "url https://example.org\n",
            "url WWW.example.org\n",
            "label [label](target)\n",
            "reference [ref]\n",
            "mention @target\n",
            "mention aegis:asset/target\n",
            "after\n",
        );
        assert_eq!(dictionary.unknown_words(markdown), ["outside", "after"]);
    }

    #[test]
    fn refuses_invalid_or_unusable_dictionaries() {
        for data in [&b"known\n\xff"[..], b"", "café\na1\n".as_bytes()] {
            assert_eq!(WordList::read(data).err(), Some(SpellError::Unavailable));
        }
    }

    #[test]
    fn bounds_the_dictionary_bytes() {
        let line = "a".repeat(63) + "\n";
        let at_limit = line.repeat(MAX_DICTIONARY_BYTES / line.len());
        assert_eq!(at_limit.len(), MAX_DICTIONARY_BYTES);
        assert!(WordList::read(at_limit.as_bytes()).is_ok());
        let over_limit = at_limit + "b";
        assert_eq!(
            WordList::read(over_limit.as_bytes()).err(),
            Some(SpellError::Unavailable)
        );
    }

    #[test]
    fn bounds_dictionary_line_count_and_length() {
        let at_count = "a\n".repeat(MAX_LINES);
        assert!(WordList::read(at_count.as_bytes()).is_ok());
        assert_eq!(
            WordList::read((at_count + "\n").as_bytes()).err(),
            Some(SpellError::Unavailable)
        );

        let at_length = "a".repeat(MAX_LINE_BYTES);
        assert!(WordList::read(format!("{at_length}\r\n").as_bytes()).is_ok());
        assert_eq!(
            WordList::read(format!("known\n{at_length}a").as_bytes()).err(),
            Some(SpellError::Unavailable)
        );
    }

    #[test]
    fn bounds_draft_bytes_and_distinct_results() {
        let dictionary = WordList::read(&b"known\n"[..]).expect("word list");
        let at_limit = "typo ".to_owned() + &" ".repeat(MAX_DRAFT_BYTES - 5);
        assert_eq!(dictionary.unknown_words(&at_limit), ["typo"]);
        assert!(dictionary.unknown_words(&(at_limit + " ")).is_empty());

        let mut words = [
            "aa", "ab", "ac", "ad", "ae", "af", "ag", "ah", "ai", "aj", "ak", "al", "am", "an",
            "ao", "ap", "aq", "ar", "as", "at", "au", "av", "aw", "ax", "ay", "az", "ba", "bb",
            "bc", "bd",
        ]
        .to_vec();
        let draft = format!("aa aa {} be", words.join(" "));
        assert_eq!(dictionary.unknown_words(&draft), words);
        words.reverse();
        assert_eq!(dictionary.unknown_words(&(words.join(" ") + " bf")), words);
    }
}
