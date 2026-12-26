//! Every word the window shows comes from the message catalogs (job 254):
//! an English literal in the window's code would stay English in Japanese.

use std::fs;
use std::path::{Path, PathBuf};

use aegis_client::i18n::{Catalog, Language};
use aegis_client::phrase::fixed_id;

/// Literals that are the same in every language: product, format and font
/// names, and names the code matches on.
const SAME_IN_EVERY_LANGUAGE: &[&str] = &[
    "AegisTARA",
    "BottomDock",
    "Consolas",
    "DOCX",
    "DejaVu Sans Mono",
    "Explorer",
    "Grid",
    "HTML",
    "JAMA",
    "Jira",
    "Polarion",
    "ReqIF",
    "SF Mono",
    "Ctrl+Enter",
    "Workbench",
    "XLSX",
    "{} — AegisTARA",
    // A stand-in tree that is replaced before anything is drawn.
    "Empty",
    // Keys in element IDs.
    "Bilingual",
    "Confidential",
    "English",
    "Internal",
    "Japanese",
    "None",
    "Secret",
];

fn sources(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).expect("source folder") {
        let path = entry.expect("entry").path();
        if path.is_dir() {
            sources(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

/// The string literals of one line, without their quotes.
fn literals(line: &str) -> Vec<&str> {
    let (mut out, mut start, mut escaped) = (Vec::new(), None, false);
    for (at, c) in line.char_indices() {
        match (c, start) {
            _ if escaped => escaped = false,
            ('\\', Some(_)) => escaped = true,
            ('"', None) => start = Some(at + 1),
            ('"', Some(from)) => {
                out.push(&line[from..at]);
                start = None;
            }
            _ => {}
        }
    }
    out
}

/// A capitalised word, a word in capitals, or words with a space between
/// them.
fn is_wording(text: &str) -> bool {
    let mut chars = text.chars();
    let capitalised = chars.next().is_some_and(|c| c.is_ascii_uppercase())
        && chars.next().is_some_and(|c| c.is_ascii_lowercase());
    let word = |w: &str| w.len() > 1 && w.chars().all(|c| c.is_ascii_alphabetic());
    let words: Vec<&str> = text.split(' ').collect();
    // The gates keep their logic symbols (OR, AND, SEQ) in every language.
    let in_capitals = text.len() > 3 && text.chars().all(|c| c.is_ascii_uppercase());
    // `{} threats, {} rows`: words beside values.
    let beside_a_value = words.len() > 1
        && words.iter().any(|w| {
            let w = w.trim_end_matches([',', '.', ':', ')']);
            w.len() > 3 && word(w)
        });
    capitalised || in_capitals || beside_a_value
}

#[test]
fn the_window_has_no_english_of_its_own() {
    let mut files = Vec::new();
    sources(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("src/app"),
        &mut files,
    );
    assert!(files.len() > 40, "the window's sources are here");
    // A fixed sentence that the catalog translates, such as the reason why a
    // file could not be read (`Phrase::Fixed`).
    let (en, ja) = (Catalog::load(Language::En), Catalog::load(Language::Ja));
    let translated = |text: &str| {
        let id = fixed_id(text);
        en.tr(&id) == text && ja.tr(&id) != format!("[{id}]")
    };
    let mut found = Vec::new();
    for path in files {
        let text = fs::read_to_string(&path).expect("source");
        let tests = ["#[cfg(test)]", "#[cfg(all(test"]
            .iter()
            .filter_map(|mark| text.find(mark))
            .min();
        let code = &text[..tests.unwrap_or(text.len())];
        for (n, line) in code.lines().enumerate() {
            let start = line.trim_start();
            let not_shown = ["//", "#[", "dock_panel!(", "unreachable!", "assert"]
                .iter()
                .any(|p| start.starts_with(p))
                || line.contains(".expect(")
                || line.contains("panic!(")
                || line.contains("eprintln!(");
            if not_shown {
                continue;
            }
            for text in literals(line) {
                if is_wording(text) && !SAME_IN_EVERY_LANGUAGE.contains(&text) && !translated(text)
                {
                    let file = path.file_name().unwrap_or_default().to_string_lossy();
                    found.push(format!("{file}:{}: {text:?}", n + 1));
                }
            }
        }
    }
    assert!(
        found.is_empty(),
        "take these from the catalog, or add them to SAME_IN_EVERY_LANGUAGE:\n{}",
        found.join("\n")
    );
}
