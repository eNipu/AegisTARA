//! Reads the findings of a security test from the file a tester delivers:
//! SARIF 2.1.0, a JSON list, a CSV table or an Excel workbook. Column and
//! field names are matched in English and Japanese, so no mapping step is
//! needed for the usual reports.
//!
//! The file comes from outside: every count and length is capped, texts lose
//! their control characters, and nothing in it is run, opened or fetched.

use std::collections::BTreeMap;

use aegis_model::{MAX_EXTERNAL_KEY_CHARS, MAX_EXTERNAL_URL_BYTES, MAX_NAME_CHARS};
use serde_json::{Map, Value};
use sha2::{Digest as _, Sha256};

/// Largest file read, in bytes.
pub const MAX_FINDINGS_BYTES: usize = 16 * 1024 * 1024;
/// Most findings in one file.
pub const MAX_FINDINGS: usize = 1_000;
/// Longest short text (severity, place, weakness, evidence), in chars.
const MAX_LINE_CHARS: usize = 300;
/// Longest details or advice, in chars.
const MAX_TEXT_CHARS: usize = 3_000;

/// What the test says about a finding now.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum FindingStatus {
    /// The weakness is there: found, or still found by the retest.
    StillThere,
    /// The tester could not say, or the file names a status we do not know.
    Unclear,
    /// The retest did not get through any more.
    Fixed,
}

/// One finding of a security test.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finding {
    /// The tester's identifier, or one made from the title and the place.
    /// A retest names the same finding by the same identifier.
    pub id: String,
    /// The title.
    pub title: String,
    /// The tester's severity as written; may be empty.
    pub severity: String,
    /// What the test says about it.
    pub status: FindingStatus,
    /// The status as written; may be empty.
    pub status_text: String,
    /// Where it was found; may be empty.
    pub place: String,
    /// The kind of weakness, for example `CWE-294`; may be empty.
    pub weakness: String,
    /// What the tester did and saw; may be empty.
    pub details: String,
    /// The tester's advice; may be empty.
    pub advice: String,
    /// The evidence the tester names: files or checksums; may be empty.
    pub evidence: String,
    /// A web address of the finding, or empty.
    pub url: String,
    /// The project IDs (`T03`, `RQ01`) the tester wrote in a column for them.
    pub project_ids: String,
}

/// The findings of one file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FindingsFile {
    /// The file's name.
    pub name: String,
    /// The SHA-256 of the file, 64 lowercase hex digits.
    pub sha256: String,
    /// The findings, in file order, each identifier once.
    pub findings: Vec<Finding>,
    /// Entries that are no findings: not tested, false positives, duplicates,
    /// notes.
    pub left_out: usize,
}

/// Why a file could not be read.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum FindingsError {
    /// The file is larger than [`MAX_FINDINGS_BYTES`].
    #[error("the file is larger than 16 MiB")]
    TooLarge,
    /// The file has more than [`MAX_FINDINGS`] findings.
    #[error("the file has more than 1000 findings")]
    TooMany,
    /// The text is not UTF-8.
    #[error("the file is not UTF-8 text")]
    NotUtf8,
    /// The file is none of the formats read.
    #[error("the file is not SARIF, JSON, CSV or an Excel workbook")]
    UnknownFormat,
    /// No column or field holds a title.
    #[error("no column with the title of a finding")]
    NoTitle,
    /// The file has no findings.
    #[error("the file has no findings")]
    Empty,
}

impl FindingsError {
    /// The message that explains it to the user.
    #[must_use]
    pub fn message_id(self) -> &'static str {
        match self {
            Self::TooLarge => "findings-error-too-large",
            Self::TooMany => "findings-error-too-many",
            Self::NotUtf8 => "findings-error-not-utf8",
            Self::UnknownFormat => "findings-error-unknown",
            Self::NoTitle => "findings-error-no-title",
            Self::Empty => "findings-error-empty",
        }
    }
}

/// The names of each field, most telling first, in the form [`key_of`]
/// gives. A retest's own column wins over the status of the first test.
const FIELDS: [(Field, &[&str]); 12] = [
    (
        Field::Id,
        &[
            "id",
            "findingid",
            "vulnid",
            "vulnerabilityid",
            "issueid",
            "ref",
            "no",
            "number",
            "番号",
            "識別子",
            "項番",
            "管理番号",
        ],
    ),
    (
        Field::Title,
        &[
            "title",
            "name",
            "finding",
            "findingname",
            "vulnerability",
            "vulnerabilityname",
            "issue",
            "summary",
            "タイトル",
            "件名",
            "脆弱性名",
            "脆弱性",
            "名称",
            "指摘事項",
            "検出事項",
        ],
    ),
    (
        Field::Severity,
        &[
            "severity",
            "risk",
            "risklevel",
            "criticality",
            "rating",
            "cvss",
            "cvssscore",
            "深刻度",
            "重大度",
            "危険度",
            "リスク",
        ],
    ),
    (
        Field::Status,
        &[
            "retest",
            "reteststatus",
            "retestresult",
            "status",
            "state",
            "result",
            "再テスト結果",
            "再検査結果",
            "再診断結果",
            "状態",
            "ステータス",
            "結果",
        ],
    ),
    (
        Field::Place,
        &[
            "location",
            "place",
            "target",
            "affected",
            "affectedasset",
            "asset",
            "component",
            "endpoint",
            "host",
            "path",
            "対象",
            "箇所",
            "場所",
            "該当箇所",
            "影響箇所",
        ],
    ),
    (
        Field::Weakness,
        &[
            "cwe", "cweid", "weakness", "category", "type", "owasp", "cve", "種別", "分類",
        ],
    ),
    (
        Field::Details,
        &[
            "description",
            "details",
            "detail",
            "impact",
            "proof",
            "poc",
            "stepstoreproduce",
            "説明",
            "内容",
            "詳細",
            "概要",
        ],
    ),
    (
        Field::Advice,
        &[
            "recommendation",
            "recommendations",
            "remediation",
            "fix",
            "solution",
            "mitigation",
            "advice",
            "推奨事項",
            "対策",
            "対策案",
            "推奨対策",
        ],
    ),
    (
        Field::Evidence,
        &[
            "evidence",
            "evidencefile",
            "evidencesha256",
            "sha256",
            "attachment",
            "attachments",
            "証跡",
            "証拠",
            "エビデンス",
        ],
    ),
    (Field::Url, &["url", "link", "permalink", "issueurl"]),
    (
        Field::ProjectIds,
        &[
            "tara",
            "taraid",
            "taraids",
            "projectid",
            "projectids",
            "threat",
            "threatid",
            "requirement",
            "requirementid",
            "control",
            "controlid",
            "脅威",
            "脅威id",
            "要件",
            "要件id",
        ],
    ),
    (Field::Kind, &["kind", "findingtype"]),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Field {
    Id,
    Title,
    Severity,
    Status,
    Place,
    Weakness,
    Details,
    Advice,
    Evidence,
    Url,
    ProjectIds,
    Kind,
}

/// Reads the findings of `bytes`, a file named `name`. The format is told
/// from the content, not from the name.
///
/// # Errors
///
/// [`FindingsError`] when the file is no list of findings or over a cap.
pub fn read_findings(name: &str, bytes: &[u8]) -> Result<FindingsFile, FindingsError> {
    if bytes.len() > MAX_FINDINGS_BYTES {
        return Err(FindingsError::TooLarge);
    }
    let raw = if bytes.starts_with(b"PK") {
        workbook(bytes)?
    } else {
        let text = std::str::from_utf8(bytes).map_err(|_| FindingsError::NotUtf8)?;
        let text = text.trim_start_matches('\u{feff}').trim();
        match serde_json::from_str::<Value>(text) {
            Ok(value) => json(&value)?,
            Err(_) if text.starts_with(['{', '[']) => return Err(FindingsError::UnknownFormat),
            Err(_) => table(&csv_rows(text)?)?,
        }
    };
    if raw.findings.is_empty() && raw.left_out == 0 {
        return Err(FindingsError::Empty);
    }
    Ok(FindingsFile {
        name: line(name, MAX_LINE_CHARS),
        sha256: hex(&Sha256::digest(bytes)),
        findings: merged(raw.findings),
        left_out: raw.left_out,
    })
}

#[derive(Default)]
struct Raw {
    findings: Vec<Finding>,
    left_out: usize,
}

impl Raw {
    /// Takes one entry's fields; an entry without a title is no finding.
    fn push(&mut self, fields: &BTreeMap<Field, String>) -> Result<(), FindingsError> {
        let get = |f: Field| fields.get(&f).map_or("", String::as_str);
        let title = line(get(Field::Title), MAX_NAME_CHARS);
        let status_text = line(get(Field::Status), MAX_LINE_CHARS);
        let no_finding = |text: &str| {
            matches!(
                key_of(text).as_str(),
                "falsepositive"
                    | "duplicate"
                    | "informational"
                    | "info"
                    | "notapplicable"
                    | "nottested"
                    | "untested"
                    | "誤検知"
                    | "重複"
                    | "未実施"
                    | "未テスト"
            )
        };
        if title.is_empty() || no_finding(&status_text) || no_finding(get(Field::Kind)) {
            self.left_out += usize::from(fields.values().any(|v| !v.trim().is_empty()));
            return Ok(());
        }
        if self.findings.len() >= MAX_FINDINGS {
            return Err(FindingsError::TooMany);
        }
        let place = line(get(Field::Place), MAX_LINE_CHARS);
        let mut id = line(get(Field::Id), MAX_EXTERNAL_KEY_CHARS);
        if id.is_empty() {
            let made = hex(&Sha256::digest(format!("{title}\n{place}")));
            id = format!("made-{}", &made[..16]);
        }
        let url = get(Field::Url).trim();
        let web = |u: &str| {
            u.len() <= MAX_EXTERNAL_URL_BYTES
                && u.bytes().all(|b| b.is_ascii_graphic())
                && (u.starts_with("https://") || u.starts_with("http://"))
                && !u.ends_with("//")
        };
        self.findings.push(Finding {
            id,
            title,
            severity: line(get(Field::Severity), MAX_LINE_CHARS),
            status: status_of(&status_text),
            status_text,
            place,
            weakness: line(get(Field::Weakness), MAX_LINE_CHARS),
            details: paragraphs(get(Field::Details)),
            advice: paragraphs(get(Field::Advice)),
            evidence: line(get(Field::Evidence), MAX_LINE_CHARS),
            url: if web(url) {
                url.to_owned()
            } else {
                String::new()
            },
            project_ids: line(get(Field::ProjectIds), MAX_LINE_CHARS),
        });
        Ok(())
    }
}

/// What a status word means. An empty one is a plain finding: a report lists
/// what was found. A word we do not know is [`FindingStatus::Unclear`], never
/// [`FindingStatus::Fixed`]: a wrong "fixed" would hide a weakness.
fn status_of(text: &str) -> FindingStatus {
    match key_of(text).as_str() {
        "" | "open" | "new" | "active" | "found" | "confirmed" | "verified" | "reproduced"
        | "reproducible" | "stillreproducible" | "stillopen" | "stillpresent"
        | "stillvulnerable" | "notfixed" | "unfixed" | "unresolved" | "reopened" | "fail"
        | "failed" | "vulnerable" | "exploited" | "unchanged" | "updated" | "未修正" | "未対策"
        | "未解決" | "再現" | "再現する" | "不合格" | "検出" | "残存" => {
            FindingStatus::StillThere
        }
        "fixed"
        | "resolved"
        | "closed"
        | "remediated"
        | "mitigated"
        | "pass"
        | "passed"
        | "notreproducible"
        | "nolongerreproducible"
        | "absent"
        | "修正済み"
        | "修正済"
        | "対策済み"
        | "対策済"
        | "解決済み"
        | "解決済"
        | "解決"
        | "合格"
        | "再現せず"
        | "再現しない" => FindingStatus::Fixed,
        _ => FindingStatus::Unclear,
    }
}

/// One finding per identifier: a weakness found in several places is one
/// finding with those places, and it is fixed only when it is fixed in all.
fn merged(findings: Vec<Finding>) -> Vec<Finding> {
    let mut out: Vec<Finding> = Vec::with_capacity(findings.len());
    let mut at: BTreeMap<String, usize> = BTreeMap::new();
    for f in findings {
        let Some(&i) = at.get(&f.id) else {
            at.insert(f.id.clone(), out.len());
            out.push(f);
            continue;
        };
        let first = &mut out[i];
        if f.status < first.status {
            first.status = f.status;
            first.status_text = f.status_text;
        }
        if !f.place.is_empty() && !first.place.split(", ").any(|p| p == f.place) {
            let both = [first.place.as_str(), f.place.as_str()];
            let both: Vec<_> = both.into_iter().filter(|p| !p.is_empty()).collect();
            first.place = line(&both.join(", "), MAX_LINE_CHARS);
        }
    }
    out
}

fn field_of(key: &str) -> Option<(Field, usize)> {
    let key = key_of(key);
    FIELDS.iter().find_map(|(field, names)| {
        names
            .iter()
            .position(|n| *n == key)
            .map(|rank| (*field, rank))
    })
}

/// `Retest result` and `retest_result` are both `retestresult`.
fn key_of(text: &str) -> String {
    text.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// The fields of one entry: for each field the first non-empty value, by the
/// rank of its name.
fn fields<'a>(entries: impl Iterator<Item = (&'a str, String)>) -> BTreeMap<Field, String> {
    let mut best: BTreeMap<Field, (usize, String)> = BTreeMap::new();
    for (key, value) in entries {
        let Some((field, rank)) = field_of(key) else {
            continue;
        };
        if value.trim().is_empty() {
            continue;
        }
        match best.get_mut(&field) {
            // Several ID columns (threat, requirement) all count.
            Some((_, have)) if field == Field::ProjectIds => {
                have.push(' ');
                have.push_str(&value);
            }
            Some((have, _)) if *have <= rank => {}
            _ => {
                best.insert(field, (rank, value));
            }
        }
    }
    best.into_iter().map(|(f, (_, v))| (f, v)).collect()
}

/// The rows of a table whose first row names the columns.
fn table(rows: &[Vec<String>]) -> Result<Raw, FindingsError> {
    let Some((header, body)) = rows.split_first() else {
        return Err(FindingsError::Empty);
    };
    let has_title = header
        .iter()
        .any(|h| field_of(h).is_some_and(|(f, _)| f == Field::Title));
    if !has_title {
        return Err(FindingsError::NoTitle);
    }
    let mut raw = Raw::default();
    for row in body {
        let cells = header.iter().map(String::as_str).zip(row.iter().cloned());
        raw.push(&fields(cells))?;
    }
    Ok(raw)
}

/// The first worksheet that has a title column.
fn workbook(bytes: &[u8]) -> Result<Raw, FindingsError> {
    let book = crate::excel::read_workbook(bytes).map_err(|_| FindingsError::UnknownFormat)?;
    for sheet in book.sheets {
        let mut rows = vec![sheet.headers];
        rows.extend(sheet.rows.into_iter().map(|(_, cells)| cells));
        match table(&rows) {
            Err(FindingsError::NoTitle | FindingsError::Empty) => {}
            other => return other,
        }
    }
    Err(FindingsError::NoTitle)
}

/// Splits comma, semicolon or tab separated text into rows (RFC 4180). The
/// separator is the one the first line uses most.
fn csv_rows(text: &str) -> Result<Vec<Vec<String>>, FindingsError> {
    let first = text.lines().next().unwrap_or_default();
    let count = |c: char| first.matches(c).count();
    let separator = [',', ';', '\t']
        .into_iter()
        .max_by_key(|&c| (count(c), c == ','))
        .unwrap_or(',');
    if text.contains('\0') {
        return Err(FindingsError::UnknownFormat);
    }
    let (mut rows, mut row, mut cell) = (Vec::new(), Vec::new(), String::new());
    let (mut quoted, mut chars) = (false, text.chars().peekable());
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                chars.next();
                cell.push('"');
            }
            '"' if quoted => quoted = false,
            '"' if cell.trim().is_empty() => {
                cell.clear();
                quoted = true;
            }
            c if quoted => cell.push(c),
            '\r' => {}
            '\n' => {
                row.push(std::mem::take(&mut cell));
                rows.push(std::mem::take(&mut row));
                if rows.len() > MAX_FINDINGS * 4 {
                    return Err(FindingsError::TooMany);
                }
            }
            c if c == separator => row.push(std::mem::take(&mut cell)),
            c => cell.push(c),
        }
    }
    row.push(cell);
    rows.push(row);
    Ok(rows)
}

/// SARIF, a list of objects, or an object that holds one.
fn json(value: &Value) -> Result<Raw, FindingsError> {
    if let Some(runs) = value.get("runs").and_then(Value::as_array) {
        return sarif(runs);
    }
    let list = value.as_array().or_else(|| {
        ["findings", "vulnerabilities", "issues", "results", "items"]
            .iter()
            .find_map(|k| value.get(k)?.as_array())
    });
    let entries = list.ok_or(FindingsError::UnknownFormat)?;
    let mut raw = Raw::default();
    let mut titled = entries.is_empty();
    for entry in entries {
        let object = entry.as_object().ok_or(FindingsError::UnknownFormat)?;
        let found = fields(object.iter().map(|(k, v)| (k.as_str(), plain(v))));
        titled |= found.contains_key(&Field::Title);
        raw.push(&found)?;
    }
    if titled {
        Ok(raw)
    } else {
        Err(FindingsError::NoTitle)
    }
}

/// A JSON value as text: lists joined, objects by their name.
fn plain(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        Value::Array(list) => {
            let parts: Vec<_> = list.iter().map(plain).filter(|p| !p.is_empty()).collect();
            parts.join(", ")
        }
        Value::Object(o) => ["title", "name", "id", "file", "path"]
            .iter()
            .find_map(|k| o.get(*k)?.as_str())
            .unwrap_or_default()
            .to_owned(),
        Value::Null | Value::Bool(_) => String::new(),
    }
}

/// The results of SARIF 2.1.0 runs (OASIS Standard, sections 3.14 and 3.27).
fn sarif(runs: &[Value]) -> Result<Raw, FindingsError> {
    let mut raw = Raw::default();
    for run in runs {
        let rules = run
            .pointer("/tool/driver/rules")
            .and_then(Value::as_array)
            .map_or(&[][..], Vec::as_slice);
        let results = run
            .get("results")
            .and_then(Value::as_array)
            .map_or(&[][..], Vec::as_slice);
        for result in results.iter().filter_map(Value::as_object) {
            raw.push(&sarif_result(result, rules))?;
        }
    }
    Ok(raw)
}

fn sarif_result(result: &Map<String, Value>, rules: &[Value]) -> BTreeMap<Field, String> {
    let text = |v: Option<&Value>| v.and_then(Value::as_str).unwrap_or_default().to_owned();
    let rule_id = text(result.get("ruleId"));
    let rule = result
        .get("ruleIndex")
        .and_then(Value::as_u64)
        .and_then(|i| rules.get(usize::try_from(i).ok()?))
        .or_else(|| rules.iter().find(|r| text(r.get("id")) == rule_id));
    let of_rule = |path: &str| text(rule.and_then(|r| r.pointer(path)));
    let message = text(result.get("message").and_then(|m| m.get("text")));
    let place = result
        .get("locations")
        .and_then(Value::as_array)
        .map(|all| {
            let all: Vec<_> = all
                .iter()
                .map(sarif_place)
                .filter(|p| !p.is_empty())
                .collect();
            all.join(", ")
        })
        .unwrap_or_default();
    // `guid` names one result of one run, so it is the last choice: the
    // others stay the same from run to run (3.27.4, 3.27.16, 3.27.17).
    let first_of = |key: &str| {
        let prints = result.get(key)?.as_object()?;
        prints.values().find_map(Value::as_str).map(str::to_owned)
    };
    let mut id = text(result.get("correlationGuid"));
    for next in [first_of("fingerprints"), first_of("partialFingerprints")] {
        if id.is_empty() {
            id = next.unwrap_or_default();
        }
    }
    if id.is_empty() && !rule_id.is_empty() {
        id = line(&format!("{rule_id} {place}"), MAX_EXTERNAL_KEY_CHARS);
    }
    if id.is_empty() {
        id = text(result.get("guid"));
    }
    let title = [
        of_rule("/shortDescription/text"),
        of_rule("/name"),
        message.lines().next().unwrap_or_default().to_owned(),
        rule_id.clone(),
    ];
    let status = match (
        text(result.get("baselineState")).as_str(),
        text(result.get("kind")).as_str(),
    ) {
        ("absent", _) | (_, "pass") => "fixed",
        (_, "review" | "open") => "review",
        (_, "informational" | "notApplicable") => "informational",
        _ => "",
    };
    // A suppressed result was looked at and dismissed (3.35).
    let dismissed = result
        .get("suppressions")
        .and_then(Value::as_array)
        .is_some_and(|all| {
            all.iter()
                .any(|s| !matches!(text(s.get("status")).as_str(), "underReview" | "rejected"))
        });
    let score = result
        .get("properties")
        .and_then(|p| p.get("security-severity"))
        .or_else(|| rule?.pointer("/properties/security-severity"))
        .map(plain)
        .unwrap_or_default();
    let tags = rule
        .and_then(|r| r.pointer("/properties/tags"))
        .and_then(Value::as_array)
        .map(|all| {
            let cwe: Vec<_> = all
                .iter()
                .filter_map(Value::as_str)
                .filter_map(|t| t.rsplit('/').next())
                .filter(|t| t.to_ascii_lowercase().starts_with("cwe-"))
                .map(str::to_ascii_uppercase)
                .collect();
            cwe.join(", ")
        })
        .unwrap_or_default();
    BTreeMap::from([
        (Field::Id, id),
        (
            Field::Title,
            title
                .into_iter()
                .find(|t| !t.is_empty())
                .unwrap_or_default(),
        ),
        (
            Field::Severity,
            if score.is_empty() {
                text(result.get("level"))
            } else {
                score
            },
        ),
        (
            Field::Status,
            if dismissed { "informational" } else { status }.to_owned(),
        ),
        (Field::Place, place),
        (
            Field::Weakness,
            if tags.is_empty() { rule_id } else { tags },
        ),
        (Field::Details, message),
        (Field::Advice, of_rule("/help/text")),
        (Field::Url, text(result.get("hostedViewerUri"))),
    ])
}

/// `src/unlock.c:42`, or the name of a place that is no file.
fn sarif_place(location: &Value) -> String {
    let uri = location
        .pointer("/physicalLocation/artifactLocation/uri")
        .and_then(Value::as_str);
    if let Some(uri) = uri {
        let row = location
            .pointer("/physicalLocation/region/startLine")
            .and_then(Value::as_u64);
        return row.map_or_else(|| uri.to_owned(), |row| format!("{uri}:{row}"));
    }
    location
        .pointer("/logicalLocations/0/fullyQualifiedName")
        .or_else(|| location.pointer("/logicalLocations/0/name"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned()
}

/// `text` on one line without control characters, at most `max` chars.
fn line(text: &str, max: usize) -> String {
    let words: Vec<&str> = text
        .split(|c: char| c.is_whitespace() || c.is_control())
        .filter(|w| !w.is_empty())
        .collect();
    cut(&words.join(" "), max)
}

/// `text` with its line breaks, without other control characters.
fn paragraphs(text: &str) -> String {
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let clean: String = text
        .chars()
        .filter(|c| *c == '\n' || !c.is_control())
        .collect();
    cut(clean.trim(), MAX_TEXT_CHARS)
}

/// At most `max` chars of `text`; a cut one ends in `…`.
pub(super) fn cut(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_owned();
    }
    let mut out: String = text.chars().take(max.saturating_sub(1)).collect();
    out.push('…');
    out
}

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    bytes.iter().fold(String::new(), |mut out, b| {
        let _ = write!(out, "{b:02x}");
        out
    })
}
