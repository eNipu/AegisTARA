//! Damaged and hostile files (SEC-20): whatever a file from outside holds,
//! the program may refuse it, but it may not crash, hang or run out of
//! memory. Every reader gets good files with random damage, inside archives
//! too, always the same damage for the same seed.
//!
//! The normal run is a short one. For a long one:
//! `AEGIS_ATTACKS=20000 cargo test --release -p aegis-client --test all damaged_files::`
//! Each input is then written to `$TMPDIR/aegis-attack-*` before it is read,
//! so the file that aborts the process stays behind.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use aegis_client::folder::WorkspaceFolder;
use aegis_client::report::{
    Block, Image, ReportContext, ReportDoc, report_doc, report_docx, report_html, report_pdf,
    report_workbook_xlsx,
};
use aegis_client::workspace::{Origin, Workspace};
use aegis_client::{diagram, doc_import, excel, findings, grid, item_text, outline, reqif};
use aegis_model::Methodology;

use crate::zip::{unzip, zip};

/// A small random number generator (xorshift), so a seed is a case.
struct Dice(u64);

impl Dice {
    fn new(seed: u64) -> Dice {
        Dice(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }

    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        usize::try_from(self.0 >> 33).expect("31 bits") % n.max(1)
    }

    fn pick<'a, T>(&mut self, from: &'a [T]) -> &'a T {
        &from[self.below(from.len())]
    }
}

/// Things parsers trip over.
const TRAPS: &[&str] = &[
    "",
    "0",
    "-1",
    "4294967296",
    "18446744073709551615",
    "99999999999999999999999999999999",
    "1e999",
    "NaN",
    "é",
    "ブ",
    "\u{FFFF}",
    "\u{0}",
    "\u{202E}",
    "\r",
    "\n\n",
    "\t",
    "\"",
    "'",
    "<",
    ">",
    "</",
    "<!--",
    "<![CDATA[",
    "&#0;",
    "&x;",
    "{",
    "}",
    "[",
    "]",
    "null",
    "[[[[[[[[[[[[[[[[",
    "((((((((((((((((",
    "> > > > > > > > ",
    "- - - - - - - - ",
    "../../../etc/hosts",
];

/// `bytes` with one to four kinds of damage.
fn damage(dice: &mut Dice, bytes: &[u8]) -> Vec<u8> {
    let mut out = bytes.to_vec();
    for _ in 0..=dice.below(4) {
        let at = dice.below(out.len() + 1);
        let end = (at + 1 + dice.below(40)).min(out.len());
        match dice.below(9) {
            0 if at < out.len() => out[at] ^= 1 << dice.below(8),
            1 if at < end => drop(out.drain(at..end)),
            2 if at < end => {
                let copy = out[at..end].repeat(1 + dice.below(50));
                out.splice(at..at, copy);
            }
            3 => {
                let trap = dice.pick(TRAPS);
                out.splice(at..at, trap.bytes());
            }
            4 => {
                let trap = dice.pick(TRAPS).repeat(1 + dice.below(3000));
                out.splice(at..at, trap.into_bytes());
            }
            // A number becomes another number.
            5 => {
                let digits: Vec<usize> = (0..out.len())
                    .filter(|i| out[*i].is_ascii_digit())
                    .collect();
                if !digits.is_empty() {
                    let from = *dice.pick(&digits);
                    let len = out[from..]
                        .iter()
                        .take_while(|b| b.is_ascii_digit())
                        .count();
                    let trap = dice.pick(&TRAPS[1..8]);
                    out.splice(from..from + len, trap.bytes());
                }
            }
            // Two places change places.
            6 if at < end => {
                let piece: Vec<u8> = out.drain(at..end).collect();
                let to = dice.below(out.len() + 1);
                out.splice(to..to, piece);
            }
            7 if dice.below(4) == 0 => out.truncate(at),
            // A stretch of random bytes.
            _ if at < end => {
                for b in &mut out[at..end] {
                    *b = u8::try_from(dice.below(256)).expect("a byte");
                }
            }
            _ => {}
        }
    }
    out
}

/// Every value inside `value`, as the way to it.
fn ways(value: &serde_json::Value, way: &str, out: &mut Vec<String>) {
    out.push(way.to_owned());
    match value {
        serde_json::Value::Array(items) => {
            for (i, item) in items.iter().enumerate() {
                ways(item, &format!("{way}/{i}"), out);
            }
        }
        serde_json::Value::Object(fields) => {
            for (name, field) in fields {
                let name = name.replace('~', "~0").replace('/', "~1");
                ways(field, &format!("{way}/{name}"), out);
            }
        }
        _ => {}
    }
}

/// JSON that stays well formed: one id takes the place of another, an entry
/// comes twice or goes missing, a number is as large as it gets.
fn damage_json(dice: &mut Dice, bytes: &[u8]) -> Option<Vec<u8>> {
    let mut json: serde_json::Value = serde_json::from_slice(bytes).ok()?;
    for _ in 0..=dice.below(3) {
        let mut all = Vec::new();
        ways(&json, "", &mut all);
        let other = json.pointer(dice.pick(&all)).cloned()?;
        let value = json.pointer_mut(dice.pick(&all))?;
        match (dice.below(6), value) {
            (0, serde_json::Value::Array(items)) if !items.is_empty() => {
                let again = dice.pick(items).clone();
                items.push(again);
            }
            (1, serde_json::Value::Array(items)) if !items.is_empty() => {
                items.remove(dice.below(items.len()));
            }
            (2, serde_json::Value::Object(fields)) if !fields.is_empty() => {
                let names: Vec<String> = fields.keys().cloned().collect();
                fields.remove(dice.pick(&names));
            }
            (3, value @ serde_json::Value::Number(_)) => {
                *value = dice.pick(&[0, 1, 255, 65_536, u64::MAX]).to_owned().into();
            }
            (4, value @ serde_json::Value::String(_)) => {
                *value = dice.pick(TRAPS).repeat(1 + dice.below(300)).into();
            }
            (_, value) if value.is_string() == other.is_string() => *value = other,
            _ => {}
        }
    }
    serde_json::to_vec(&json).ok()
}

/// Damage to a file; in an archive usually to one of the files inside.
fn damage_file(dice: &mut Dice, bytes: &[u8]) -> Vec<u8> {
    if !bytes.starts_with(b"PK") || dice.below(4) == 0 {
        return damage(dice, bytes);
    }
    let mut files = unzip(bytes);
    let which = dice.below(files.len());
    files[which].1 = damage(dice, &files[which].1);
    zip(&files)
}

/// How many cases each reader gets.
fn cases(normal: u64) -> (u64, bool) {
    std::env::var("AEGIS_ATTACKS")
        .ok()
        .and_then(|n| n.parse().ok())
        .map_or((normal, false), |n| (n, true))
}

/// Gives `read` damaged copies of `samples` on several threads and collects
/// every crash and every case that takes more than a few seconds.
fn attack(name: &str, normal: u64, samples: &[Vec<u8>], read: impl Fn(&[u8]) + Sync) {
    attack_with(name, normal, samples, damage_file, read);
}

fn attack_with(
    name: &str,
    normal: u64,
    samples: &[Vec<u8>],
    damage: fn(&mut Dice, &[u8]) -> Vec<u8>,
    read: impl Fn(&[u8]) + Sync,
) {
    const THREADS: u64 = 6;
    assert!(!samples.is_empty(), "{name} needs samples");
    for sample in samples {
        read(sample);
    }
    let (cases, keep) = cases(normal);
    let read = &read;
    let failures: Vec<String> = std::thread::scope(|threads| {
        let workers: Vec<_> = (0..THREADS)
            .map(|worker| {
                threads.spawn(move || {
                    let file = std::env::temp_dir().join(format!("aegis-attack-{name}-{worker}"));
                    let mut failures = Vec::new();
                    for seed in (worker..cases).step_by(6) {
                        let mut dice = Dice::new(seed + 1);
                        let sample = dice.pick(samples);
                        let bytes = damage(&mut dice, sample);
                        if keep {
                            std::fs::write(&file, &bytes).expect("keeps the case");
                        }
                        let start = Instant::now();
                        let crashed = catch_unwind(AssertUnwindSafe(|| read(&bytes))).is_err();
                        let slow = start.elapsed() > Duration::from_secs(5);
                        if crashed || slow {
                            let case = file.with_extension(seed.to_string());
                            std::fs::write(&case, &bytes).expect("keeps the case");
                            let what = if crashed { "crashed" } else { "was slow" };
                            failures.push(format!("{what}: {}", case.display()));
                        }
                    }
                    let _ = std::fs::remove_file(&file);
                    failures
                })
            })
            .collect();
        workers
            .into_iter()
            .flat_map(|w| w.join().expect("a worker"))
            .collect()
    });
    assert!(
        failures.is_empty(),
        "{name}: {} of {cases} cases\n{}",
        failures.len(),
        failures[..failures.len().min(10)].join("\n")
    );
}

fn repository(path: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(path)
}

fn files(folder: &str, ending: &str) -> Vec<Vec<u8>> {
    let mut paths: Vec<PathBuf> = std::fs::read_dir(repository(folder))
        .expect("the folder")
        .map(|e| e.expect("an entry").path())
        .filter(|p| p.extension().is_some_and(|e| e == ending))
        .collect();
    paths.sort();
    paths
        .iter()
        .map(|p| std::fs::read(p).expect("reads"))
        .collect()
}

fn workspace() -> Workspace {
    let m = Arc::new(Methodology::iso21434_r155().expect("builtin"));
    let mut ws = Workspace::empty(Arc::clone(&m));
    let ops = aegis_client::sample::sample_ops(&m, "mira", 1_792_956_600_000).expect("sample");
    ws.apply(ops, Origin::Edit).expect("applies");
    ws
}

fn context() -> ReportContext {
    ReportContext {
        project: "Brake ECU".into(),
        user: "Mira Chen".into(),
        now_ms: 1_792_956_600_000,
        seq: 42,
        unsaved: false,
        community: false,
    }
}

const TEXT: &str = "# Item\n\nThe **gateway** sends [status](https://example.org) to `CAN_1`.\n\n\
- one\n  - two\n    1. three\n\n| a | b |\n| --- | ---: |\n| 1 | 2 |\n\n> quote\n\n```mermaid\nflowchart LR\n\
  tcu[Telematics unit] -->|CAN| gw{{Gateway}}\n  subgraph car [Car]\n    gw -.-> brake((Brake))\n  end\n```\n\n\
![x](y.png) <b>html</b> $a^2$ [^1]\n\n[^1]: note\n";

#[test]
fn test_reports() {
    let sarif = br#"{"version":"2.1.0","runs":[{"tool":{"driver":{"name":"scan","rules":[{"id":"R1","name":"Rule"}]}},"results":[{"ruleId":"R1","level":"error","message":{"text":"Debug port open"},"locations":[{"physicalLocation":{"artifactLocation":{"uri":"a.c"},"region":{"startLine":3}}}]}]}]}"#;
    let list = br#"[{"id":"F-1","title":"Debug port open","severity":"high","status":"open","tara_id":"T00"},{"id":"F-2","title":"x"}]"#;
    let mut samples = files("docs/manual/samples/findings", "csv");
    samples.push(sarif.to_vec());
    samples.push(list.to_vec());
    samples.push(report_workbook_xlsx(&workspace()));
    attack("findings", 1500, &samples, |bytes| {
        for name in ["a.csv", "a.sarif", "a.json", "a.xlsx"] {
            let _ = findings::read_findings(name, bytes);
        }
    });
}

#[test]
fn workbooks() {
    let ws = workspace();
    let samples = [report_workbook_xlsx(&ws)];
    attack("workbooks", 600, &samples, |bytes| {
        if let Ok(book) = excel::read_workbook(bytes) {
            for sheet in &book.sheets {
                let mapping = excel::ExcelMapping {
                    sheet: Some(sheet.name.clone()),
                    ..excel::ExcelMapping::default()
                };
                let _ = excel::preview_import(ws.project(), &book, &mapping, "mira", 1);
            }
        }
    });
}

#[test]
fn requirement_files() {
    let ws = workspace();
    let samples = files("crates/aegis-client/tests/fixtures/reqif", "reqif");
    attack("requirements", 1500, &samples, |bytes| {
        let _ = reqif::import_reqif(ws.project(), &String::from_utf8_lossy(bytes), "mira", 1);
    });
}

#[test]
fn word_documents() {
    let samples = [report_docx(&report_doc(&workspace(), &context())).expect("a Word file")];
    attack("word", 200, &samples, |bytes| {
        let _ = doc_import::import_document_bytes(doc_import::ImportFormat::Docx, bytes);
    });
}

#[test]
fn pdf_documents() {
    let samples = [report_pdf(&workspace(), &context()).expect("a PDF")];
    attack("pdf", 200, &samples, |bytes| {
        let _ = doc_import::import_document_bytes(doc_import::ImportFormat::Pdf, bytes);
    });
}

#[test]
fn texts() {
    let ws = workspace();
    let tree = ws
        .project()
        .attack_trees()
        .next()
        .map(|(_, _, t)| t.clone());
    let outline_text = "OR Open the car\n  AND Copy the key\n    Record the signal [x=1]\n    Replay it\n  Break a window\n";
    let samples = [
        TEXT.as_bytes().to_vec(),
        outline_text.as_bytes().to_vec(),
        b"a\tb\n\"c\nd\"\t\"e\"\"f\"\n".to_vec(),
    ];
    attack("texts", 2500, &samples, |bytes| {
        let text = String::from_utf8_lossy(bytes);
        let _ = item_text::format_markdown_text(&text);
        let _ = item_text::lint_markdown_text(&text);
        let blocks = item_text::split_markdown_blocks(&text);
        let _ = item_text::join_markdown_blocks(&blocks);
        let _ = item_text::extract_headings(&text);
        let _ = item_text::display_markdown(ws.project(), &text, "gone");
        let _ = doc_import::import_document_bytes(doc_import::ImportFormat::Markdown, bytes);
        let _ = outline::parse_outline_annotated(&text, tree.as_ref());
        let _ = grid::parse_tsv(&text);
        for source in [text.as_ref(), text.split("```").nth(1).unwrap_or("")] {
            if let Ok(d) = diagram::parse_mermaid(source.trim_start_matches("mermaid")) {
                let _ = diagram::to_svg(&d);
            }
        }
    });
}

#[test]
fn pictures() {
    let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 90 60"><defs><linearGradient id="g"><stop offset="0" stop-color="#fff"/></linearGradient><clipPath id="c"><rect width="50" height="50"/></clipPath><marker id="m" markerWidth="8" markerHeight="8"><path d="M0,0 L8,4 z"/></marker></defs><style>.a{fill:url(#g)}</style><g transform="rotate(5) scale(1.1)" clip-path="url(#c)"><rect class="a" width="40" height="20" rx="3" stroke="#123" stroke-dasharray="4 2"/><text x="9" y="30" font-size="12">Gateway</text><path d="M0,30 C10,20 40,20 60,30" marker-end="url(#m)"/></g></svg>"##;
    let word = report_docx(&report_doc(&workspace(), &context())).expect("a Word file");
    let mut samples: Vec<Vec<u8>> = unzip(&word)
        .into_iter()
        .filter(|(name, _)| name.starts_with("word/media/"))
        .map(|(_, bytes)| bytes)
        .collect();
    samples.push(svg.to_vec());
    samples.push(svg.to_vec());
    attack("pictures", 300, &samples, |bytes| {
        let doc = ReportDoc {
            title: "x".into(),
            watermark: String::new(),
            language: "en".into(),
            blocks: vec![Block::Image(Image {
                media_type: "image/png".into(),
                bytes: bytes.to_vec(),
                alt: "x".into(),
                logo: false,
            })],
        };
        report_docx(&doc).expect("a picture never stops an export");
    });
}

fn copy_folder(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).expect("a folder");
    for entry in std::fs::read_dir(from).expect("the folder") {
        let entry = entry.expect("an entry");
        let target = to.join(entry.file_name());
        if entry.file_type().expect("a kind").is_dir() {
            copy_folder(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), target).expect("copies");
        }
    }
}

fn paths_in(folder: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(folder).expect("the folder") {
        let path = entry.expect("an entry").path();
        if path.is_dir() {
            paths_in(&path, out);
        } else {
            out.push(path);
        }
    }
    out.sort();
}

#[test]
fn project_folders() {
    let source = repository("docs/manual/samples/en/ecu");
    let mut paths = Vec::new();
    paths_in(&source, &mut paths);
    // The first byte says which file of the folder the rest replaces.
    let samples: Vec<Vec<u8>> = paths
        .iter()
        .enumerate()
        .map(|(i, path)| {
            let mut bytes = vec![u8::try_from(i).expect("few files")];
            bytes.extend(std::fs::read(path).expect("reads"));
            bytes
        })
        .collect();
    let m = Arc::new(Methodology::iso21434_r155().expect("builtin"));
    let number = std::sync::atomic::AtomicU64::new(0);
    let harm = |dice: &mut Dice, bytes: &[u8]| {
        let (which, rest) = bytes.split_first().expect("a file");
        let json = (dice.below(6) > 0).then(|| damage_json(dice, rest));
        let mut out = vec![*which];
        out.extend(json.flatten().unwrap_or_else(|| damage(dice, rest)));
        out
    };
    attack_with("folders", 400, &samples, harm, |bytes| {
        let Some((which, rest)) = bytes.split_first() else {
            return;
        };
        let n = number.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!("aegis-damaged-{}-{n}", std::process::id()));
        copy_folder(&source, &root);
        let path = &paths[usize::from(*which) % paths.len()];
        let inside = path.strip_prefix(&source).expect("inside");
        std::fs::write(root.join(inside), rest).expect("writes");
        if let Ok((_, project)) = WorkspaceFolder::open(&root, Arc::clone(&m)) {
            // What opens must also show and print.
            let ws = Workspace::new(project, 0);
            let _ = report_html(&ws, &context());
            let _ = diagram::item_diagram_source(ws.project());
        }
        std::fs::remove_dir_all(&root).expect("removes its own folder");
    });
}
