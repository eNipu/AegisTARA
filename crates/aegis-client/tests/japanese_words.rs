//! In a Japanese window, no sentence of the client library is English (job
//! 266). The sentences start in the source as message ids, as English words
//! of an undo name or as fixed English sentences, so these tests read the
//! source and look each of them up in the catalogs.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use aegis_client::i18n::{Catalog, Language};
use aegis_client::phrase::fixed_id;

const EN: &str = include_str!("../locales/en/main.ftl");
const JA: &str = include_str!("../locales/ja/main.ftl");
const PSEUDO: &str = include_str!("../locales/pseudo/main.ftl");

/// Messages with English words only: names of methods and an address.
const SAME_IN_JAPANESE: &[&str] = &[
    "app-settings-update-address-placeholder",
    "company-stride",
    "findings-history",
    "library-facet-stride",
    "suggestion-note",
    "tree-and",
    // The methodology brings the word.
    "undo-noun-cybersecurity-goal",
];

/// One string literal of a source file.
struct Literal {
    text: String,
    line: usize,
    /// Where it stands in [`Source::code`].
    at: usize,
}

/// A source file without comments and unit tests. Every string literal is
/// cut out of `code`, which keeps only its two quotes.
struct Source {
    file: String,
    code: String,
    literals: Vec<Literal>,
}

impl Source {
    fn read(path: &Path) -> Self {
        let text = fs::read_to_string(path).expect("source file");
        let file = path.display().to_string();
        let file = file.rsplit("crates/").next().unwrap_or(&file).to_owned();
        Self::parse(file, &text)
    }

    fn of(relative: &str) -> Self {
        Self::read(&Path::new(env!("CARGO_MANIFEST_DIR")).join(relative))
    }

    /// Linear in the length of `text`.
    fn parse(file: String, text: &str) -> Self {
        let mut out = Self {
            file,
            code: String::with_capacity(text.len()),
            literals: Vec::new(),
        };
        let mut rest = text;
        while let Some(c) = rest.chars().next() {
            if out.code.ends_with("#[cfg(test)]") {
                break;
            }
            let word_before = out
                .code
                .ends_with(|c: char| c.is_alphanumeric() || c == '_');
            if rest.starts_with("//") {
                rest = &rest[rest.find('\n').unwrap_or(rest.len())..];
            } else if rest.starts_with("/*") {
                rest = &rest[rest.find("*/").map_or(rest.len(), |end| end + 2)..];
            } else if let Some(hashes) = raw_string(rest).filter(|_| !word_before) {
                let from = rest.find('"').expect("the opening quote") + 1;
                let close = format!("\"{}", "#".repeat(hashes));
                let len = rest[from..].find(&close).expect("the closing quote");
                out.push(text, rest, rest[from..from + len].to_owned());
                rest = &rest[from + len + close.len()..];
            } else if c == '"' {
                let len = closing_quote(&rest[1..]);
                out.push(text, rest, unescape(&rest[1..=len]));
                rest = &rest[len + 2..];
            } else if let Some(len) = char_literal(rest) {
                out.code.push_str("' '");
                rest = &rest[len..];
            } else {
                out.code.push(c);
                rest = &rest[c.len_utf8()..];
            }
        }
        out
    }

    fn push(&mut self, whole: &str, rest: &str, text: String) {
        let from = whole.len() - rest.len();
        self.literals.push(Literal {
            text,
            line: self
                .literals
                .last()
                .map_or(1, |l| l.line)
                .max(whole[..from].matches('\n').count() + 1),
            at: self.code.len(),
        });
        self.code.push_str("\"\"");
    }

    /// The code right before a literal.
    fn before(&self, literal: &Literal) -> &str {
        self.code[..literal.at].trim_end()
    }

    /// The code right after a literal.
    fn after(&self, literal: &Literal) -> &str {
        self.code[literal.at + 2..].trim_start()
    }

    /// The function whose argument list holds the literal: `notice` for
    /// `self.notice(Severity::Info, "…")`.
    fn callee(&self, literal: &Literal) -> &str {
        let mut depth = 0;
        for (at, c) in self.code[..literal.at].char_indices().rev() {
            match c {
                ')' | ']' | '}' => depth += 1,
                '(' if depth == 0 => {
                    let head = &self.code[..at];
                    let from = head
                        .rfind(|c: char| !(c.is_alphanumeric() || c == '_' || c == ':'))
                        .map_or(0, |i| i + 1);
                    return &head[from..];
                }
                '(' | '[' | '{' if depth > 0 => depth -= 1,
                '[' | '{' | ';' if depth == 0 => return "",
                _ => {}
            }
        }
        ""
    }

    /// The code from `start` to the end of that item, and its literals.
    fn item(&self, start: &str) -> (&str, Vec<&Literal>) {
        let from = self
            .code
            .find(start)
            .unwrap_or_else(|| panic!("{}: no `{start}`", self.file));
        let end = self.code[from..].find("\n}").expect("the end of the item");
        let range = from..from + end;
        let literals = self
            .literals
            .iter()
            .filter(|l| range.contains(&l.at))
            .collect();
        (&self.code[range], literals)
    }

    /// The variants of `pub enum name`.
    fn variants(&self, name: &str) -> BTreeSet<String> {
        let (body, _) = self.item(&format!("pub enum {name} {{"));
        body.lines()
            .filter_map(|line| line.strip_prefix("    "))
            .filter(|line| line.starts_with(|c: char| c.is_ascii_uppercase()))
            .map(|line| {
                let end = line.find(|c: char| !c.is_alphanumeric());
                line[..end.unwrap_or(line.len())].to_owned()
            })
            .collect()
    }

    fn place(&self, literal: &Literal) -> String {
        format!("{}:{}: {:?}", self.file, literal.line, literal.text)
    }
}

/// The number of `#` if `text` starts with a raw string.
fn raw_string(text: &str) -> Option<usize> {
    let marks = text.strip_prefix('b').unwrap_or(text).strip_prefix('r')?;
    let quote = marks.find(|c| c != '#')?;
    marks[quote..].starts_with('"').then_some(quote)
}

fn closing_quote(text: &str) -> usize {
    let mut escaped = false;
    text.find(|c| {
        let closes = c == '"' && !escaped;
        escaped = c == '\\' && !escaped;
        closes
    })
    .expect("the closing quote")
}

/// The length of a char literal; `'a` alone is a lifetime.
fn char_literal(text: &str) -> Option<usize> {
    let inner = text.strip_prefix('\'')?;
    let len = if let Some(escape) = inner.strip_prefix('\\') {
        let first = escape.chars().next()?.len_utf8();
        1 + first + escape[first..].find('\'')?
    } else {
        inner.chars().next()?.len_utf8()
    };
    inner[len..].starts_with('\'').then_some(len + 2)
}

/// Joins a literal that goes on in the next line, and reads `\"`.
fn unescape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('\\') {
        out.push_str(&rest[..at]);
        rest = &rest[at + 1..];
        if let Some(next) = rest.strip_prefix('\n') {
            rest = next.trim_start();
        } else if let Some(next) = rest.strip_prefix('"') {
            out.push('"');
            rest = next;
        } else {
            out.push('\\');
            let len = rest.chars().next().map_or(0, char::len_utf8);
            out.push_str(&rest[..len]);
            rest = &rest[len..];
        }
    }
    out + rest
}

/// Every source file below `crates/<folder>`.
fn sources(folder: &str) -> Vec<Source> {
    fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
        for entry in fs::read_dir(dir).expect("source folder") {
            let path = entry.expect("entry").path();
            if path.is_dir() {
                walk(&path, out);
            } else if path.extension().is_some_and(|e| e == "rs") {
                out.push(path);
            }
        }
    }
    let mut paths = Vec::new();
    walk(
        &Path::new(env!("CARGO_MANIFEST_DIR")).with_file_name(folder),
        &mut paths,
    );
    paths.sort();
    paths.iter().map(|path| Source::read(path)).collect()
}

/// The messages of one catalog, by id. The catalogs are generated and edited
/// in one simple form: `id = text`, with the rest of a long text indented.
fn messages(catalog: &str) -> BTreeMap<&str, String> {
    let mut out: BTreeMap<&str, String> = BTreeMap::new();
    let mut id = None;
    for line in catalog.lines() {
        if line.starts_with(' ') {
            if let Some(text) = id.and_then(|id| out.get_mut(id)) {
                text.push(' ');
                text.push_str(line.trim());
            }
        } else if let Some((name, text)) = line
            .split_once(" =")
            .filter(|(name, _)| !name.starts_with('#'))
        {
            let old = out.insert(name, text.trim().to_owned());
            assert!(old.is_none(), "{name} is in the catalog twice");
            id = Some(name);
        } else {
            id = None;
        }
    }
    out
}

/// `text` without its placeholders, and the names of their values.
fn split_values(text: &str) -> (String, BTreeSet<&str>) {
    let (mut words, mut values, mut rest) = (String::new(), BTreeSet::new(), text);
    while let Some((head, tail)) = rest.split_once('{') {
        words.push_str(head);
        let (value, tail) = tail.split_once('}').unwrap_or((tail, ""));
        values.extend(value.trim().strip_prefix('$'));
        rest = tail;
    }
    (words + rest, values)
}

fn is_japanese(text: &str) -> bool {
    text.chars()
        .any(|c| matches!(c, '\u{3040}'..='\u{30FF}' | '\u{4E00}'..='\u{9FFF}'))
}

/// Whether `text` has a word of three letters or more.
fn has_a_word(text: &str) -> bool {
    text.split(|c: char| !c.is_ascii_alphabetic())
        .any(|word| word.len() > 2)
}

fn assert_none(found: &[String], what: &str) {
    assert!(found.is_empty(), "{what}:\n{}", found.join("\n"));
}

#[test]
fn every_message_is_in_all_catalogs_and_in_japanese() {
    let (en, ja, pseudo) = (messages(EN), messages(JA), messages(PSEUDO));
    let ids = |m: &BTreeMap<&str, String>| -> BTreeSet<String> {
        m.keys().map(|id| (*id).to_owned()).collect()
    };
    for (name, other) in [("ja", &ja), ("pseudo", &pseudo)] {
        let missing: Vec<String> = ids(&en).difference(&ids(other)).cloned().collect();
        assert_none(
            &missing,
            &format!("only in the English catalog, not in {name}"),
        );
        let extra: Vec<String> = ids(other).difference(&ids(&en)).cloned().collect();
        assert_none(
            &extra,
            &format!("only in {name}, not in the English catalog"),
        );
    }
    let mut found = Vec::new();
    for (id, english) in &en {
        let (words, _) = split_values(english);
        let same = SAME_IN_JAPANESE.contains(id);
        if has_a_word(&words) && is_japanese(&ja[id]) == same {
            found.push(format!("{id} = {}", ja[id]));
        }
    }
    assert_none(&found, "translate these, or correct SAME_IN_JAPANESE");
}

#[test]
fn every_undo_name_has_its_words() {
    let en = messages(EN);
    let labels = Source::of("src/undo_label.rs");
    let commands = Source::of("src/commands.rs");
    let id = |prefix: &str, words: &str| fixed_id(words).replacen("fixed", prefix, 1);
    let mut missing = Vec::new();
    let mut seen = 0;
    for (source, item) in [
        (&labels, "pub fn describe("),
        (&labels, "fn parts("),
        (&labels, "fn element_kind_name("),
        (&commands, "    pub fn bulk_label("),
    ] {
        let (_, mut literals) = source.item(item);
        if source.file.ends_with("commands.rs") {
            // A method ends before the end of its `impl`.
            let from = source.code.find(item).expect("the method");
            let end = from + source.code[from..].find("\n    }\n").expect("its end");
            literals.retain(|l| l.at < end);
        }
        assert!(!literals.is_empty(), "{item} has the words");
        for literal in literals {
            let words = literal.text.as_str();
            let (before, after) = (source.before(literal), source.after(literal));
            // Not a word: the key of an element's description, and the
            // comparisons with a verb or a noun.
            if before.ends_with("==") || words.is_empty() {
                continue;
            }
            seen += 1;
            let has = |id: String| en.contains_key(id.as_str());
            let verb = has(id("undo-do", words)) && has(id("undo-did", words));
            let noun = has(id("undo-noun", words));
            // `("remove", "asset", …)`: the first one is the verb.
            let is_verb =
                before.ends_with("verb:") || (before.ends_with('(') && after.starts_with(','));
            let is_noun = before.ends_with("noun:");
            let known = match (is_verb, is_noun) {
                (true, _) => verb,
                (_, true) => noun,
                _ => verb || noun,
            };
            if !known {
                missing.push(source.place(literal));
            }
        }
    }
    assert!(seen > 200, "the undo names are here: {seen}");
    assert_none(
        &missing,
        "add undo-do-… and undo-did-… for a verb, undo-noun-… for a noun",
    );
}

/// The errors of the model may grow, so their explanations end with a
/// general sentence. No variant of today may get only that.
#[test]
fn every_error_of_the_model_has_its_own_sentence() {
    let error = Source::of("../aegis-model/src/error.rs");
    let store = Source::of("../aegis-model/src/store/mod.rs");
    let model = Source::of("src/explain/model.rs");
    let pack = Source::of("src/explain/pack.rs");
    let mut missing = Vec::new();
    for (declared, name, explained, item) in [
        (&error, "EntityKind", &model, "fn kind_id("),
        (&error, "ModelError", &model, "impl Explain for ModelError"),
        (
            &error,
            "MethodologyError",
            &pack,
            "impl Explain for MethodologyError",
        ),
        (&error, "StoreError", &pack, "impl Explain for StoreError"),
        (
            &error,
            "WorkspaceProblem",
            &pack,
            "impl Explain for WorkspaceProblem",
        ),
        (&error, "PackError", &pack, "impl Explain for PackError"),
        (&store, "Limit", &pack, "impl Explain for Limit"),
        (&store, "VocabKind", &pack, "(kind: VocabKind)"),
    ] {
        let variants = declared.variants(name);
        assert!(variants.len() > 2, "{name} has variants");
        let (body, _) = explained.item(item);
        let named: BTreeSet<&str> = body
            .split("::")
            .skip(1)
            .map(|tail| {
                let end = tail.find(|c: char| !(c.is_alphanumeric() || c == '_'));
                &tail[..end.unwrap_or(tail.len())]
            })
            .collect();
        missing.extend(
            variants
                .iter()
                .filter(|v| !named.contains(v.as_str()))
                // The general word is the right one here.
                .filter(|v| (name, v.as_str()) != ("EntityKind", "Element"))
                .map(|v| format!("{name}::{v}")),
        );
    }
    assert_none(&missing, "explain these in src/explain/");
}

/// Calls whose first argument is a message id.
const LOOKUPS: &[&str] = &["Phrase::new", "tr", "tr_with", "too_many", "too_many_bytes"];

#[test]
fn every_message_id_in_the_source_exists() {
    let en = messages(EN);
    let mut missing = Vec::new();
    let mut seen = 0;
    for source in sources("aegis-client/src")
        .into_iter()
        .chain(sources("aegis-workbench/src"))
    {
        let explains = source.file.contains("/explain");
        for literal in &source.literals {
            let id = literal.text.as_str();
            let looked_up =
                source.before(literal).ends_with('(') && LOOKUPS.contains(&source.callee(literal));
            let is_id = id.contains('-')
                && id
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
            if !(looked_up || (explains && is_id)) {
                continue;
            }
            seen += 1;
            if !en.contains_key(id) {
                missing.push(source.place(literal));
            }
        }
    }
    assert!(seen > 1500, "the messages are used here: {seen}");
    assert_none(&missing, "no such message in the catalogs");
}

/// Calls that take a fixed English sentence for the user.
const SENTENCE_CALLS: &[(&str, &[&str])] = &[
    (
        "aegis-client/src",
        &[
            "Phrase::Fixed",
            "ClientError::Protocol",
            "ClientError::Transport",
            "EditError::Library",
            "ExcelError::InvalidArchive",
            "ExcelError::TooLarge",
            "ExcelError::WorksheetLimit",
            "FolderError::Reviews",
            "LibraryError::Invalid",
            "LibraryError::Limit",
            "abort_drain",
            "failed",
            "history_cleared",
            "journal_error",
            "lose_lease",
            "notice",
            "on_failure",
        ],
    ),
    ("aegis-workbench/src", &["Phrase::Fixed"]),
    (
        "aegis-model/src",
        &[
            "CompatibilityError::MalformedHeader",
            "LibraryError::Invalid",
            "LibraryError::Limit",
        ],
    ),
    (
        "aegis-license/src",
        &[
            "LicenseError::BadKeyList",
            "ManifestError::Invalid",
            "invalid",
        ],
    ),
];

/// Files with sentences that are content of a project, not of the window. The
/// step templates of `suggest.rs` have their own messages (`template_id`).
fn is_content(file: &str) -> bool {
    ["/demo/", "/sample.rs", "/suggest.rs"]
        .iter()
        .any(|part| file.contains(part))
}

#[test]
fn every_fixed_sentence_has_its_message() {
    let words = Catalog::load(Language::En);
    let mut unused: BTreeSet<String> = messages(EN)
        .into_keys()
        .filter(|id| id.starts_with("fixed-"))
        .map(str::to_owned)
        .collect();
    let mut missing = Vec::new();
    let mut seen = 0;
    for (folder, calls) in SENTENCE_CALLS {
        for source in sources(folder) {
            let converts = *folder == "aegis-client/src" && !is_content(&source.file);
            for literal in &source.literals {
                // `Err("…".into())`: a `Phrase` made of the sentence.
                let is_sentence = calls.contains(&source.callee(literal))
                    || (converts && source.after(literal).starts_with(".into()"));
                let id = fixed_id(&literal.text);
                // The same words in both places, not only the same id.
                if words.tr(&id) == literal.text {
                    unused.remove(&id);
                    seen += 1;
                } else if is_sentence && literal.text.contains(' ') {
                    missing.push(source.place(literal));
                }
            }
        }
    }
    assert!(seen > 250, "the sentences are here: {seen}");
    assert_none(&missing, "add `fixed-…` messages for these sentences");
    let unused: Vec<String> = unused.into_iter().collect();
    assert_none(&unused, "no code has these sentences");
}

/// The list of changes on the server names each kind of edit.
#[test]
fn every_kind_of_change_has_a_name() {
    let ja = messages(JA);
    let missing: Vec<String> = Source::of("../aegis-model/src/op.rs")
        .variants("Op")
        .into_iter()
        .map(|op| {
            op.chars().fold("change".to_owned(), |mut id, c| {
                if c.is_ascii_uppercase() {
                    id.push('-');
                }
                id.push(c.to_ascii_lowercase());
                id
            })
        })
        .filter(|id| !ja.contains_key(id.as_str()))
        .collect();
    assert_none(&missing, "add these names of changes");
}

#[test]
fn the_reader_of_the_source_finds_literals_and_their_calls() {
    let source = Source::parse(
        "a.rs".to_owned(),
        "// \"no\"\nlet a = notice(b::C, \"one \\\n   two\");\nerr('\"', r#\"a\"b\"#)\n#[cfg(test)]\nx(\"no\")",
    );
    let found: Vec<(&str, usize, &str)> = source
        .literals
        .iter()
        .map(|l| (l.text.as_str(), l.line, source.callee(l)))
        .collect();
    assert_eq!(found, [("one two", 2, "notice"), ("a\"b", 4, "err")]);
}
