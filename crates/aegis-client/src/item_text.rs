//! Markdown texts of the item definition (job 195): mention links, toolbar
//! text changes and `@` lookup. Pure functions; no function panics on any
//! UTF-8 input.
//!
//! All offsets are UTF-8 byte offsets into the text. Every range passed in
//! is clamped to the text length and moved back to a char boundary before
//! any slicing.

use std::ops::Range;

use aegis_model::{ElementId, ElementKind, ElementRef, LinkTarget, Project};

use crate::explorer::Owner;
use crate::i18n::Catalog;
use crate::pages::{palette_elements, selection_visual_id};
use crate::phrase::{Explain, Phrase};
use crate::table::selection_label;
use crate::view::Selection;
use crate::workspace::Workspace;

/// Scheme of every mention href.
const SCHEME: &str = "aegis:";
/// What sits between a mention's label and its href.
const OPEN: &str = "](aegis:";

/// The href of a mention of `sel`: `aegis:<kind>/<uuid>`. `None` for a
/// tree node, which cannot be mentioned.
///
/// ```
/// use aegis_client::{item_text::mention_href, view::Selection};
/// let id = aegis_model::AssetId::new_v7();
/// assert_eq!(mention_href(Selection::Asset(id)), Some(format!("aegis:asset/{id}")));
/// ```
#[must_use]
pub fn mention_href(sel: Selection) -> Option<String> {
    use Selection as S;
    let (kind, id) = match sel {
        S::Component(i) => ("component", i.to_string()),
        S::Interface(i) => ("interface", i.to_string()),
        S::DataFlow(i) => ("data-flow", i.to_string()),
        S::TrustBoundary(i) => ("trust-boundary", i.to_string()),
        S::Asset(i) => ("asset", i.to_string()),
        S::Damage(i) => ("damage", i.to_string()),
        S::Threat(i) => ("threat", i.to_string()),
        S::Tree(i) => ("tree", i.to_string()),
        S::TreeNode(..) => return None,
        S::SharedStep(i) => ("shared-step", i.to_string()),
        S::Control(i) => ("control", i.to_string()),
        S::Goal(i) => ("goal", i.to_string()),
        S::Claim(i) => ("claim", i.to_string()),
        S::Party(i) => ("party", i.to_string()),
        S::Condition(i) => ("condition", i.to_string()),
        S::Assumption(i) => ("assumption", i.to_string()),
        S::MisuseCase(i) => ("misuse-case", i.to_string()),
        S::System(i) => ("system", i.to_string()),
    };
    Some(format!("{SCHEME}{kind}/{id}"))
}

/// The element a mention href points at; `None` for any other scheme, an
/// unknown kind or a UUID that does not parse.
///
/// ```
/// use aegis_client::item_text::parse_mention;
/// assert_eq!(parse_mention("https://example.com"), None);
/// ```
#[must_use]
pub fn parse_mention(href: &str) -> Option<Selection> {
    use Selection as S;
    let (kind, id) = href.strip_prefix(SCHEME)?.split_once('/')?;
    Some(match kind {
        "component" => S::Component(id.parse().ok()?),
        "interface" => S::Interface(id.parse().ok()?),
        "data-flow" => S::DataFlow(id.parse().ok()?),
        "trust-boundary" => S::TrustBoundary(id.parse().ok()?),
        "asset" => S::Asset(id.parse().ok()?),
        "damage" => S::Damage(id.parse().ok()?),
        "threat" => S::Threat(id.parse().ok()?),
        "tree" => S::Tree(id.parse().ok()?),
        "shared-step" => S::SharedStep(id.parse().ok()?),
        "control" => S::Control(id.parse().ok()?),
        "goal" => S::Goal(id.parse().ok()?),
        "claim" => S::Claim(id.parse().ok()?),
        "party" => S::Party(id.parse().ok()?),
        "condition" => S::Condition(id.parse().ok()?),
        "assumption" => S::Assumption(id.parse().ok()?),
        "misuse-case" => S::MisuseCase(id.parse().ok()?),
        "system" => S::System(id.parse().ok()?),
        _ => return None,
    })
}

/// `"<visual id> <name>"` of `sel`, or `None` when the element is gone.
#[must_use]
pub fn mention_label(project: &Project, sel: Selection) -> Option<String> {
    let name = selection_label(project, sel);
    if name.is_empty() {
        return None;
    }
    Some(format!("{} {name}", selection_visual_id(project, sel)))
}

/// The Markdown link `[<label>](<href>)` that mentions `sel`, with `\`, `[`
/// and `]` escaped in the label; `None` when the element is gone or is a
/// tree node.
#[must_use]
pub fn mention_markdown(project: &Project, sel: Selection) -> Option<String> {
    let href = mention_href(sel)?;
    let label = mention_label(project, sel)?;
    Some(format!("[{}]({href})", escape(&label)))
}

/// Escapes `\`, `[` and `]` with a backslash.
fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if matches!(c, '\\' | '[' | ']') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// Drops the backslash before any escaped char.
fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c == '\\'
            && let Some(next) = chars.next()
        {
            out.push(next);
            continue;
        }
        out.push(c);
    }
    out
}

/// One mention found in a text.
struct Found<'a> {
    /// Byte range of the whole `[label](href)`.
    span: Range<usize>,
    /// Label as written (still escaped).
    label: &'a str,
    /// Href as written.
    href: &'a str,
    /// Element the href points at.
    sel: Selection,
}

/// Every mention in `text`, left to right, never overlapping. Linear time:
/// the backward search for `[` and the forward search for `)` reuse what
/// the previous candidate already scanned.
fn scan(text: &str) -> Vec<Found<'_>> {
    let b = text.as_bytes();
    let mut out = Vec::new();
    let (mut from, mut search) = (0, 0);
    // Backward cache: nearest usable `[` before `back_done` (None after a newline).
    let (mut back_done, mut back_open) = (0, None);
    // Forward cache: first `)` or `\n` at or after the last href start.
    let mut stop_cache: Option<Option<usize>> = None;
    while let Some(rel) = text.get(search..).and_then(|t| t.find(OPEN)) {
        let m = search + rel;
        search = m + 1;
        let lo = from.max(back_done);
        let mut open = None;
        let mut i = m;
        let mut hit_line = false;
        while i > lo {
            i -= 1;
            match b.get(i) {
                Some(b'\n') => {
                    hit_line = true;
                    break;
                }
                Some(b'[') if i == 0 || b.get(i - 1) != Some(&b'\\') => {
                    open = Some(i);
                    break;
                }
                _ => {}
            }
        }
        if open.is_none() && !hit_line && lo == back_done && back_done > from {
            open = back_open;
        }
        back_done = m;
        back_open = open;
        let href_start = m + 2;
        let body = m + OPEN.len();
        let stop = match stop_cache {
            Some(c) if c.is_none_or(|s| s >= body) => c,
            _ => {
                let c = b
                    .get(body..)
                    .and_then(|t| t.iter().position(|&x| x == b')' || x == b'\n'))
                    .map(|p| p + body);
                stop_cache = Some(c);
                c
            }
        };
        let (Some(open), Some(close)) = (open, stop.filter(|&s| b.get(s) == Some(&b')'))) else {
            continue;
        };
        let (Some(label), Some(href)) = (text.get(open + 1..m), text.get(href_start..close)) else {
            continue;
        };
        let Some(sel) = parse_mention(href) else {
            continue;
        };
        out.push(Found {
            span: open..close + 1,
            label,
            href,
            sel,
        });
        from = close + 1;
        search = from;
    }
    out
}

/// Copies `text`, writing each mention through `render`.
fn rewrite(text: &str, mut render: impl FnMut(&Found<'_>, &mut String)) -> String {
    let mut out = String::with_capacity(text.len());
    let mut pos = 0;
    for f in scan(text) {
        out.push_str(text.get(pos..f.span.start).unwrap_or_default());
        render(&f, &mut out);
        pos = f.span.end;
    }
    out.push_str(text.get(pos..).unwrap_or_default());
    out
}

/// `text` for display: each mention shows the element's current visual ID
/// and name; a mention of a removed element keeps its old label followed by
/// `(<removed>)`. Hrefs and all other text are unchanged.
///
/// ```
/// use aegis_client::item_text::display_markdown;
/// # let m = std::sync::Arc::new(aegis_model::Methodology::iso21434_r155().map_err(|_| ())?);
/// let p = aegis_model::Project::new(m);
/// assert_eq!(display_markdown(&p, "[a](https://x)", "removed"), "[a](https://x)");
/// # Ok::<(), ()>(())
/// ```
#[must_use]
pub fn display_markdown(project: &Project, text: &str, removed: &str) -> String {
    rewrite(text, |f, out| {
        let label = match mention_label(project, f.sel) {
            Some(l) => escape(&l),
            None => format!("{} ({})", f.label, escape(removed)),
        };
        out.push_str(&format!("[{label}]({})", f.href));
    })
}

/// `text` with every mention replaced by its plain label (current label, or
/// the old one when the element is gone), for reports.
#[must_use]
pub fn mentions_as_text(project: &Project, text: &str) -> String {
    rewrite(text, |f, out| {
        out.push_str(&mention_label(project, f.sel).unwrap_or_else(|| unescape(f.label)));
    })
}

/// The `@query` that ends at `cursor`: its byte range and the query after
/// the `@` (empty right after the `@`). The `@` must start the text or
/// follow whitespace, `(` or `[`; the query is at most 40 chars of letters,
/// digits, `-`, `_` and `.`.
///
/// ```
/// use aegis_client::item_text::mention_query;
/// assert_eq!(mention_query("see @br", 7), Some((4..7, "br")));
/// assert_eq!(mention_query("a@b", 3), None);
/// ```
#[must_use]
pub fn mention_query(text: &str, cursor: usize) -> Option<(Range<usize>, &str)> {
    let before = text.get(..cursor)?;
    let mut at = None;
    for (n, (i, c)) in before.char_indices().rev().enumerate() {
        if c == '@' {
            at = Some(i);
            break;
        }
        if n >= 40 || !(c.is_alphanumeric() || matches!(c, '-' | '_' | '.')) {
            return None;
        }
    }
    let at = at?;
    let prev = before.get(..at)?.chars().next_back();
    if !prev.is_none_or(|c| c.is_whitespace() || c == '(' || c == '[') {
        return None;
    }
    Some((at..cursor, before.get(at + 1..)?))
}

/// One element offered after `@`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mention {
    /// The element.
    pub target: Selection,
    /// `"<visual id> <name>"`.
    pub label: String,
    /// The link to insert, from [`mention_markdown`].
    pub markdown: String,
}

/// Elements matching `query`, at most `limit`, in palette order: those
/// whose visual ID starts with the query first, then those whose name
/// contains it (both case-insensitive). An empty query lists the first
/// `limit` elements.
#[must_use]
pub fn mention_candidates(ws: &Workspace, query: &str, limit: usize) -> Vec<Mention> {
    let p = ws.project();
    let els: Vec<_> = palette_elements(ws)
        .into_iter()
        .filter(|e| mention_href(e.target).is_some())
        .collect();
    let q = query.to_lowercase();
    let by_id = |e: &&crate::pages::PaletteElement| e.visual_id.to_lowercase().starts_with(&q);
    let picked: Vec<_> = if q.is_empty() {
        els.iter().collect()
    } else {
        els.iter()
            .filter(by_id)
            .chain(
                els.iter()
                    .filter(|e| !by_id(e) && e.name.to_lowercase().contains(&q)),
            )
            .collect()
    };
    picked
        .into_iter()
        .filter_map(|e| {
            Some(Mention {
                target: e.target,
                label: format!("{} {}", e.visual_id, e.name),
                markdown: mention_markdown(p, e.target)?,
            })
        })
        .take(limit)
        .collect()
}

/// A toolbar button of the Markdown editor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format<'a> {
    /// `**bold**`, toggled.
    Bold,
    /// `_italic_`, toggled.
    Italic,
    /// `## ` before each touched line, toggled.
    Heading,
    /// `- ` before each touched line, toggled.
    BulletList,
    /// `1. `, `2. `, ... before each touched line, toggled.
    NumberedList,
    /// `- [ ] ` before each touched line, toggled.
    TaskList,
    /// `` `code` ``, toggled.
    InlineCode,
    /// A link around the selection, or around `label` when it is empty.
    Link {
        /// Link text used when nothing is selected.
        label: &'a str,
    },
    /// A two-column table after the selection.
    Table {
        /// Word written into each header cell.
        header: &'a str,
    },
}

/// One edit of a text: replace `range` of the old text by `text`, then
/// select `select` (offsets in the new text).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextChange {
    /// Replaced range of the old text.
    pub range: Range<usize>,
    /// Replacement.
    pub text: String,
    /// Selection in the new text.
    pub select: Range<usize>,
}

/// `i` clamped to `text` and moved back to a char boundary.
fn floor(text: &str, i: usize) -> usize {
    let mut i = i.min(text.len());
    while !text.is_char_boundary(i) {
        i -= 1;
    }
    i
}

/// The change a toolbar button makes to `text` with `sel` selected.
///
/// ```
/// use aegis_client::item_text::{format_change, Format};
/// let c = format_change("a brake", 2..7, Format::Bold);
/// assert_eq!((c.range, c.text.as_str(), c.select), (2..7, "**brake**", 4..9));
/// ```
#[must_use]
pub fn format_change(text: &str, sel: Range<usize>, format: Format<'_>) -> TextChange {
    let (a, b) = (floor(text, sel.start), floor(text, sel.end));
    let (s, e) = (a.min(b), a.max(b));
    let inner = text.get(s..e).unwrap_or_default();
    match format {
        Format::Bold => wrap(text, s, e, "**"),
        Format::Italic => wrap(text, s, e, "_"),
        Format::Heading => lines(text, s, e, |_| "## ".to_owned(), |l| l.strip_prefix("## ")),
        Format::BulletList => lines(text, s, e, |_| "- ".to_owned(), |l| l.strip_prefix("- ")),
        Format::NumberedList => lines(text, s, e, |n| format!("{n}. "), strip_number),
        Format::TaskList => lines(text, s, e, |_| "- [ ] ".to_owned(), strip_task),
        Format::InlineCode => wrap(text, s, e, "`"),
        Format::Link { label } => {
            let shown = if inner.is_empty() { label } else { inner };
            let url = s + shown.len() + 3;
            TextChange {
                range: s..e,
                text: format!("[{shown}](https://)"),
                select: url..url + "https://".len(),
            }
        }
        Format::Table { header } => {
            let gap = if e != 0 && !text.get(..e).unwrap_or_default().ends_with('\n') {
                "\n\n"
            } else {
                ""
            };
            let first = e + gap.len() + 2;
            TextChange {
                range: e..e,
                text: format!("{gap}| {header} | {header} |\n| --- | --- |\n|  |  |\n"),
                select: first..first + header.len(),
            }
        }
    }
}

/// Wraps `s..e` in `marker`, or unwraps it when the markers sit right
/// around it.
fn wrap(text: &str, s: usize, e: usize, marker: &str) -> TextChange {
    let m = marker.len();
    let inner = text.get(s..e).unwrap_or_default();
    let before = text.get(..s).unwrap_or_default();
    let after = text.get(e..).unwrap_or_default();
    if before.ends_with(marker) && after.starts_with(marker) {
        return TextChange {
            range: s - m..e + m,
            text: inner.to_owned(),
            select: s - m..e - m,
        };
    }
    TextChange {
        range: s..e,
        text: format!("{marker}{inner}{marker}"),
        select: s + m..e + m,
    }
}

/// `line` without a leading `<digits>. `.
fn strip_number(line: &str) -> Option<&str> {
    let rest = line.trim_start_matches(|c: char| c.is_ascii_digit());
    (rest.len() < line.len())
        .then_some(rest)?
        .strip_prefix(". ")
}

/// `line` without a leading `- [ ] `, `- [x] `, or `- [X] `.
fn strip_task(line: &str) -> Option<&str> {
    line.strip_prefix("- [ ] ")
        .or_else(|| line.strip_prefix("- [x] "))
        .or_else(|| line.strip_prefix("- [X] "))
}

/// Whether `line` (ignoring leading spaces/tabs) begins with a Markdown list marker.
fn is_list_line(line: &str) -> bool {
    let trimmed = line.trim_start_matches([' ', '\t']);
    strip_task(trimmed).is_some()
        || trimmed.starts_with("- ")
        || trimmed.starts_with("* ")
        || strip_number(trimmed).is_some()
}

/// Computes an Obsidian/Logseq-style smart Enter edit at `cursor`:
/// - On a non-empty list item (`- `, `* `, `N. `, `- [ ] `, `- [x] `), inserts a
///   newline with the matching continuation prefix (incrementing numbered lists).
/// - On an empty list item (just the prefix and optional whitespace), clears the
///   list prefix so a second Enter cleanly exits the list.
/// - Returns `None` on non-list lines so normal Enter applies.
#[must_use]
pub fn smart_enter_change(text: &str, cursor: usize) -> Option<TextChange> {
    let cursor = floor(text, cursor);
    let before = text.get(..cursor)?;
    let line_start = before.rfind('\n').map_or(0, |i| i + 1);
    let line_end = text
        .get(cursor..)
        .and_then(|t| t.find('\n'))
        .map_or(text.len(), |i| cursor + i);
    let line_before = text.get(line_start..cursor)?;
    let full_line = text.get(line_start..line_end)?;
    let indent_len = line_before.len() - line_before.trim_start_matches([' ', '\t']).len();
    let indent = line_before.get(..indent_len)?;
    let rest_before = line_before.get(indent_len..)?;
    let rest_full = full_line.get(indent_len..)?;

    let (continuation, after_prefix_full) = if let Some(after) = strip_task(rest_before) {
        let _ = after;
        (
            format!("{indent}- [ ] "),
            strip_task(rest_full).unwrap_or(""),
        )
    } else if let Some(after) = rest_before.strip_prefix("- ") {
        let _ = after;
        (
            format!("{indent}- "),
            rest_full.strip_prefix("- ").unwrap_or(""),
        )
    } else if let Some(after) = rest_before.strip_prefix("* ") {
        let _ = after;
        (
            format!("{indent}* "),
            rest_full.strip_prefix("* ").unwrap_or(""),
        )
    } else if strip_number(rest_before).is_some() {
        let digits = rest_before.split_once(". ").map(|(d, _)| d).unwrap_or("1");
        let next = digits.parse::<usize>().unwrap_or(1).saturating_add(1);
        (
            format!("{indent}{next}. "),
            strip_number(rest_full).unwrap_or(""),
        )
    } else {
        return None;
    };

    if after_prefix_full.trim().is_empty() {
        return Some(TextChange {
            range: line_start..line_end,
            text: String::new(),
            select: line_start..line_start,
        });
    }

    let inserted = format!("\n{continuation}");
    let caret = cursor + inserted.len();
    Some(TextChange {
        range: cursor..cursor,
        text: inserted,
        select: caret..caret,
    })
}

/// Computes a 2-space indent (`outdent == false`) or outdent (`outdent == true`)
/// for every line touched by `sel`, matching Obsidian/Logseq list indentation.
/// Returns `None` if indenting non-list lines or if outdenting lines with no leading indent.
#[must_use]
pub fn indent_line_change(text: &str, sel: Range<usize>, outdent: bool) -> Option<TextChange> {
    let (a, b) = (floor(text, sel.start), floor(text, sel.end));
    let (s, e) = (a.min(b), a.max(b));
    let start = text
        .get(..s)
        .and_then(|t| t.rfind('\n'))
        .map_or(0, |i| i + 1);
    let end = text
        .get(e..)
        .and_then(|t| t.find('\n'))
        .map_or(text.len(), |i| e + i);
    let block = text.get(start..end)?;
    let block_lines: Vec<&str> = block.split('\n').collect();

    if !outdent {
        if !block_lines.iter().any(|l| is_list_line(l)) {
            return None;
        }
        let new = block_lines
            .iter()
            .map(|l| format!("  {l}"))
            .collect::<Vec<_>>()
            .join("\n");
        let select = if s == e {
            (s + 2)..(s + 2)
        } else {
            start..start + new.len()
        };
        return Some(TextChange {
            range: start..end,
            text: new,
            select,
        });
    }

    let mut changed = false;
    let mut first_removed = 0usize;
    let mut out_lines = Vec::with_capacity(block_lines.len());
    for (idx, l) in block_lines.iter().enumerate() {
        let (stripped, removed) = if let Some(rest) = l.strip_prefix("  ") {
            (rest, 2)
        } else if let Some(rest) = l.strip_prefix('\t') {
            (rest, 1)
        } else if let Some(rest) = l.strip_prefix(' ') {
            (rest, 1)
        } else {
            (*l, 0)
        };
        if removed > 0 {
            changed = true;
            if idx == 0 {
                first_removed = removed;
            }
        }
        out_lines.push(stripped);
    }
    if !changed {
        return None;
    }
    let new = out_lines.join("\n");
    let select = if s == e {
        let pos = s.saturating_sub(first_removed).max(start);
        pos..pos
    } else {
        start..start + new.len()
    };
    Some(TextChange {
        range: start..end,
        text: new,
        select,
    })
}

/// Toggles a line prefix on every line touched by `s..e`. Empty lines are
/// skipped, except that a block of only empty lines gets the prefix.
fn lines(
    text: &str,
    s: usize,
    e: usize,
    prefix: impl Fn(usize) -> String,
    strip: impl Fn(&str) -> Option<&str>,
) -> TextChange {
    let start = text
        .get(..s)
        .and_then(|t| t.rfind('\n'))
        .map_or(0, |i| i + 1);
    let end = text
        .get(e..)
        .and_then(|t| t.find('\n'))
        .map_or(text.len(), |i| e + i);
    let block = text.get(start..end).unwrap_or_default();
    let all_empty = block.split('\n').all(str::is_empty);
    let remove = !all_empty
        && block
            .split('\n')
            .all(|l| l.is_empty() || strip(l).is_some());
    let mut n = 0;
    let new: Vec<String> = block
        .split('\n')
        .map(|l| {
            if l.is_empty() && !all_empty {
                return String::new();
            }
            n += 1;
            match strip(l) {
                Some(rest) if remove => rest.to_owned(),
                Some(_) => l.to_owned(),
                None => format!("{}{l}", prefix(n)),
            }
        })
        .collect();
    let new = new.join("\n");
    TextChange {
        select: start..start + new.len(),
        range: start..end,
        text: new,
    }
}

/// Which text an Item definition section holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SectionKind {
    /// The description of the item (or of one system).
    Description,
    /// The scope of the analysis.
    Scope,
}

/// One text section of the Item definition tab.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextSection {
    /// Which section.
    pub kind: SectionKind,
    /// What the text belongs to, for `Edit::SetDescription`.
    pub target: ElementRef,
    /// The text; empty when none is set.
    pub text: String,
    /// Whether the text belongs to the whole project, not to one system.
    pub project_wide: bool,
}

/// The text sections for `owner`: the description (of the system for
/// [`Owner::System`], else of the item), then the scope of the analysis.
#[must_use]
pub fn item_text_sections(project: &Project, owner: Owner) -> Vec<TextSection> {
    let (target, project_wide) = match owner {
        Owner::System(s) => (ElementRef::Element(s), false),
        Owner::Project | Owner::Unassigned => (ElementRef::ItemDescription, true),
    };
    let text = |t| project.description(t).unwrap_or_default().to_owned();
    vec![
        TextSection {
            kind: SectionKind::Description,
            target,
            text: text(target),
            project_wide,
        },
        TextSection {
            kind: SectionKind::Scope,
            target: ElementRef::ItemScope,
            text: text(ElementRef::ItemScope),
            project_wide: true,
        },
    ]
}

/// One function or assumption listed on the Item definition tab.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ItemEntry {
    /// What the entry's text belongs to.
    pub target: ElementRef,
    /// Visual ID, such as `FN00`.
    pub visual_id: String,
    /// Name.
    pub name: String,
    /// Description; empty when none is set.
    pub text: String,
}

/// The functions of `owner`: all for [`Owner::Project`]; for a system those
/// linked to a component of that system; for [`Owner::Unassigned`] those
/// linked to no component that has a system. In element order.
#[must_use]
pub fn item_functions(project: &Project, owner: Owner) -> Vec<ItemEntry> {
    let systems = |e: &aegis_model::Element| -> Vec<Option<ElementId>> {
        e.links()
            .iter()
            .filter_map(|t| match t {
                LinkTarget::Component(c) => project.component_idx(c),
                _ => None,
            })
            .map(|i| project.component_system(i))
            .collect()
    };
    project
        .elements(ElementKind::Function)
        .filter(|(_, e)| match owner {
            Owner::Project => true,
            Owner::System(s) => systems(e).contains(&Some(s)),
            Owner::Unassigned => systems(e).iter().all(Option::is_none),
        })
        .map(|(id, e)| {
            let target = ElementRef::Element(id);
            ItemEntry {
                target,
                visual_id: project.element_visual_id(id).unwrap_or_default(),
                name: e.name().to_owned(),
                text: project.description(target).unwrap_or_default().to_owned(),
            }
        })
        .collect()
}

/// A structural Markdown lint finding reported by the Weavon linter (D45).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MarkdownDiagnostic {
    /// Stable Weavon lint code (e.g. `"W001"`, `"W003"`).
    pub code: String,
    /// Weavon's English description of the finding.
    pub message: String,
    /// Where it is in the text, in bytes; `None` if it is about the whole.
    pub range: Option<Range<usize>>,
}

impl Explain for MarkdownDiagnostic {
    fn phrase(&self) -> Phrase {
        Phrase::new(match self.code.as_str() {
            "W001" => "md-lint-heading",
            "W002" => "md-lint-image",
            "W003" => "md-lint-link",
            "W004" => "md-lint-duplicate",
            "W005" => "md-lint-fragment",
            "W007" => "md-lint-table",
            "W008" => "md-lint-reference",
            _ => "md-lint-other",
        })
        .with("message", &self.message)
    }
}

/// Formats `text` into canonical Pandoc/GFM Markdown using Weavon's AST-verified
/// formatter (`weavon::fmt::format_markdown`, D45). Preserves document semantics.
///
/// # Errors
///
/// Parsing failed, or the AST equivalence check rejected the formatted output.
pub fn format_markdown_text(text: &str) -> Result<String, Phrase> {
    if text.trim().is_empty() {
        return Ok(String::new());
    }
    let mut ctx = weavon::Context::pure();
    let res = weavon::fmt::format_markdown(text, &weavon::fmt::FmtOptions::default(), &mut ctx)
        .map_err(|e| Phrase::new("md-format-failed").with("detail", e))?;
    // The formatter writes `<br>` as `` `<br>`{=html} ``, which only Pandoc
    // understands; a text with HTML in it stays as it is.
    if res.formatted.contains("{=html}") && !text.contains("{=html}") {
        return Ok(text.to_owned());
    }
    Ok(res.formatted)
}

/// Lints `text` with Weavon's structural document linter (`weavon::lint`, D45),
/// detecting skipped heading levels (`W001`), missing image alt text (`W002`),
/// empty links (`W003`), duplicate identifiers (`W004`), and headerless tables (`W007`).
#[must_use]
pub fn lint_markdown_text(text: &str) -> Vec<MarkdownDiagnostic> {
    if text.trim().is_empty() {
        return Vec::new();
    }
    let Some(reader) = weavon::formats::text_reader("markdown") else {
        return Vec::new();
    };
    let mut ctx = weavon::Context::pure();
    let mut read = weavon::ReaderOptions::default();
    read.extensions = weavon::default_extensions("markdown");
    // `[Scope](#1-scope)` for "1. Scope", as GitHub and most editors name it.
    read.extensions
        .enable(weavon::Extension::GfmAutoIdentifiers);
    let Ok(doc) = reader.read(&weavon::Sources::from_text(text), &read, &mut ctx) else {
        return Vec::new();
    };
    let opts = weavon::lint::LintOptions {
        check_local_files: false,
        ..weavon::lint::LintOptions::default()
    };
    weavon::lint::lint_document(&doc, Some(text), &opts, &mut ctx)
        .into_iter()
        .map(|d| MarkdownDiagnostic {
            range: d.primary.map(|at| {
                let start = floor(text, at.start as usize);
                start..floor(text, at.end as usize).max(start)
            }),
            code: d.code,
            message: d.message,
        })
        .collect()
}

/// Every assumption of the project, in project order.
#[must_use]
pub fn item_assumptions(project: &Project) -> Vec<ItemEntry> {
    project
        .assumptions()
        .map(|(_, id, a)| {
            let target = ElementRef::Assumption(id);
            ItemEntry {
                target,
                visual_id: selection_visual_id(project, Selection::Assumption(id)),
                name: a.name().to_owned(),
                text: project.description(target).unwrap_or_default().to_owned(),
            }
        })
        .collect()
}

/// Visual block classification used by the Logseq-style inline Markdown editor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MarkdownBlockKind {
    /// `# Heading`.
    Heading1,
    /// `## Heading`.
    Heading2,
    /// `### Heading`.
    Heading3,
    /// `#### Heading` (or deeper).
    Heading4,
    /// `> Quote`.
    Quote,
    /// Fenced code block (```` ``` ```` or `~~~`).
    CodeFence,
    /// `- [ ]` / `- [x]` checklist.
    Checklist,
    /// `- ` or `* ` bullet list.
    BulletList,
    /// `1. ` numbered list.
    NumberedList,
    /// Pipe-delimited Markdown table.
    Table,
    /// `---` / `***` / `___` horizontal divider.
    Divider,
    /// Plain paragraph.
    Paragraph,
}

/// Classifies a single Markdown block by its first non-empty line for live
/// inline typography while editing.
#[must_use]
pub fn block_kind(block: &str) -> MarkdownBlockKind {
    let Some(first) = block.lines().map(str::trim).find(|l| !l.is_empty()) else {
        return MarkdownBlockKind::Paragraph;
    };
    if first.starts_with("```") || first.starts_with("~~~") {
        MarkdownBlockKind::CodeFence
    } else if first.starts_with("#### ") || first == "####" {
        MarkdownBlockKind::Heading4
    } else if first.starts_with("### ") || first == "###" {
        MarkdownBlockKind::Heading3
    } else if first.starts_with("## ") || first == "##" {
        MarkdownBlockKind::Heading2
    } else if first.starts_with("# ") || first == "#" {
        MarkdownBlockKind::Heading1
    } else if first.starts_with('>') {
        MarkdownBlockKind::Quote
    } else if strip_task(first).is_some() {
        MarkdownBlockKind::Checklist
    } else if first.starts_with("- ") || first.starts_with("* ") {
        MarkdownBlockKind::BulletList
    } else if strip_number(first).is_some() {
        MarkdownBlockKind::NumberedList
    } else if first.starts_with('|') {
        MarkdownBlockKind::Table
    } else if first == "---" || first == "***" || first == "___" {
        MarkdownBlockKind::Divider
    } else {
        MarkdownBlockKind::Paragraph
    }
}

/// Splits Markdown `text` into Logseq-style logical blocks separated by blank
/// lines, keeping fenced code blocks (` ``` ` / `~~~`) intact even when they
/// contain internal blank lines. Empty text yields a single empty block.
#[must_use]
pub fn split_markdown_blocks(text: &str) -> Vec<String> {
    if text.is_empty() {
        return vec![String::new()];
    }
    let mut blocks: Vec<String> = Vec::new();
    let mut current: Vec<&str> = Vec::new();
    let mut fence: Option<&str> = None;

    for line in text.split('\n') {
        let trimmed = line.trim_start();
        if let Some(marker) = fence {
            current.push(line);
            if trimmed.starts_with(marker) {
                fence = None;
            }
            continue;
        }
        if trimmed.starts_with("```") {
            fence = Some("```");
            current.push(line);
            continue;
        }
        if trimmed.starts_with("~~~") {
            fence = Some("~~~");
            current.push(line);
            continue;
        }
        if line.trim().is_empty() {
            if !current.is_empty() {
                blocks.push(current.join("\n"));
                current.clear();
            }
        } else {
            current.push(line);
        }
    }
    if !current.is_empty() {
        blocks.push(current.join("\n"));
    }
    if blocks.is_empty() {
        blocks.push(String::new());
    }
    blocks
}

/// Joins Logseq-style blocks back into a single Markdown document separated by
/// blank lines.
#[must_use]
pub fn join_markdown_blocks(blocks: &[String]) -> String {
    blocks.join("\n\n")
}

/// Extracts all unique ATX headings (`#`..`####`) in `text` (ignoring fenced
/// code blocks), preserving document order.
#[must_use]
pub fn extract_headings(text: &str) -> Vec<(u8, String)> {
    let mut out: Vec<(u8, String)> = Vec::new();
    let mut seen: Vec<String> = Vec::new();
    let mut fence: Option<&str> = None;

    for line in text.lines() {
        let trimmed = line.trim();
        if let Some(marker) = fence {
            if trimmed.starts_with(marker) {
                fence = None;
            }
            continue;
        }
        if trimmed.starts_with("```") {
            fence = Some("```");
            continue;
        }
        if trimmed.starts_with("~~~") {
            fence = Some("~~~");
            continue;
        }
        let hashes = trimmed.bytes().take_while(|&b| b == b'#').count();
        if (1..=4).contains(&hashes) {
            let rest = trimmed.get(hashes..).unwrap_or_default();
            if let Some(title) = rest.strip_prefix(' ') {
                let title = title.trim();
                if !title.is_empty() {
                    let key = title.to_lowercase();
                    if !seen.contains(&key) {
                        seen.push(key);
                        out.push((hashes as u8, title.to_owned()));
                    }
                }
            }
        }
    }
    out
}

/// Which trigger opened the inline editor suggestion menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SuggestionTrigger {
    /// Leading `#` heading trigger at the start of a line.
    Heading,
    /// Leading `/` slash-command trigger at line start or after whitespace.
    Slash,
}

/// What accepting an [`EditorSuggestion`] performs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SuggestionAction {
    /// Replace the trigger range with `insert` and place the caret.
    InsertText,
    /// Replace the trigger range with `@` to immediately open element mentions.
    OpenMention,
    /// Run Weavon AST-verified Markdown formatting on the active draft.
    FormatDocument,
}

/// One live suggestion offered as the user types `#` or `/`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EditorSuggestion {
    /// Primary title shown in the popup row.
    pub label: String,
    /// Secondary hint shown on the right side of the row.
    pub detail: String,
    /// Markdown text inserted when `action == SuggestionAction::InsertText`.
    pub insert: String,
    /// Optional caret byte offset inside `insert` (`None` places caret at end).
    pub cursor_offset: Option<usize>,
    /// Lucide icon name.
    pub icon: &'static str,
    /// Action taken when accepted.
    pub action: SuggestionAction,
}

/// Detects an active `#` heading or `/` slash-command trigger ending at
/// `cursor` (UTF-8 byte offset), returning the trigger kind, replacement range,
/// and query text.
#[must_use]
pub fn suggestion_query(
    text: &str,
    cursor: usize,
) -> Option<(SuggestionTrigger, Range<usize>, &str)> {
    let cursor = floor(text, cursor);
    let before = text.get(..cursor)?;
    let line_start = before.rfind('\n').map_or(0, |i| i + 1);
    let line_before = before.get(line_start..)?;

    // 1. Check slash-command trigger: `/` at line start or right after whitespace.
    let mut slash = None;
    for (n, (rel, c)) in line_before.char_indices().rev().enumerate() {
        if c == '/' {
            slash = Some(line_start + rel);
            break;
        }
        if n >= 32 || !(c.is_alphanumeric() || matches!(c, '-' | '_' | ' ')) {
            break;
        }
    }
    if let Some(pos) = slash {
        let prev = before.get(..pos).and_then(|s| s.chars().next_back());
        if prev.is_none_or(char::is_whitespace) {
            return Some((
                SuggestionTrigger::Slash,
                pos..cursor,
                before.get(pos + 1..)?,
            ));
        }
    }

    // 2. Check heading trigger: line begins (after optional spaces) with 1..=4 `#`.
    let indent_len = line_before.len() - line_before.trim_start_matches(' ').len();
    let trimmed = line_before.get(indent_len..)?;
    if trimmed.is_empty() || trimmed.len() > 48 {
        return None;
    }
    let hashes = trimmed.bytes().take_while(|&b| b == b'#').count();
    if !(1..=4).contains(&hashes) {
        return None;
    }
    let rest = trimmed.get(hashes..)?;
    if !rest.is_empty() && !rest.starts_with(' ') {
        return None;
    }
    Some((
        SuggestionTrigger::Heading,
        (line_start + indent_len)..cursor,
        trimmed,
    ))
}

/// The catalog ids of the section titles a TARA item text usually has.
const TARA_HEADER_TEMPLATES: [&str; 8] = [
    "md-title-overview",
    "md-title-scope",
    "md-title-functions",
    "md-title-architecture",
    "md-title-assumptions",
    "md-title-assets",
    "md-title-surface",
    "md-title-residual",
];

/// Returns ranked live suggestions for `trigger` and `query`, incorporating
/// existing `doc_headings` from the current document. Labels, hints and the
/// inserted section titles are in the language of `words`.
#[must_use]
pub fn suggest_completions(
    trigger: SuggestionTrigger,
    query: &str,
    doc_headings: &[(u8, String)],
    words: &Catalog,
) -> Vec<EditorSuggestion> {
    match trigger {
        SuggestionTrigger::Heading => suggest_heading_completions(query, doc_headings, words),
        SuggestionTrigger::Slash => suggest_slash_completions(query, words),
    }
}

fn suggest_heading_completions(
    query: &str,
    doc_headings: &[(u8, String)],
    words: &Catalog,
) -> Vec<EditorSuggestion> {
    let hashes = query.bytes().take_while(|&b| b == b'#').count().clamp(1, 4);
    let tail = query.get(hashes..).unwrap_or_default().trim();
    let tail_lower = tail.to_lowercase();
    let prefix = "#".repeat(hashes);
    let mut out: Vec<EditorSuggestion> = Vec::new();
    let mut seen_inserts: Vec<String> = Vec::new();

    let push_unique =
        |out: &mut Vec<EditorSuggestion>, seen: &mut Vec<String>, item: EditorSuggestion| {
            let key = item.insert.trim().to_lowercase();
            if !seen.contains(&key) {
                seen.push(key);
                out.push(item);
            }
        };

    // 1. Heading level quick picks.
    let levels = [
        (1, "md-heading-1-hint"),
        (2, "md-heading-2-hint"),
        (3, "md-heading-3-hint"),
        (4, "md-heading-4-hint"),
    ];
    for (lvl, detail) in levels {
        let label = heading_label(lvl, words);
        let matches_level = if tail_lower.is_empty() {
            lvl >= hashes || (hashes == 4 && lvl == 4)
        } else {
            label.to_lowercase().contains(&tail_lower) || format!("h{lvl}").contains(&tail_lower)
        };
        if matches_level {
            push_unique(
                &mut out,
                &mut seen_inserts,
                EditorSuggestion {
                    label,
                    detail: words.tr(detail),
                    insert: format!("{} ", "#".repeat(lvl)),
                    cursor_offset: None,
                    icon: heading_icon(lvl),
                    action: SuggestionAction::InsertText,
                },
            );
        }
    }

    // 2. Existing headings in the current document.
    for (lvl, title) in doc_headings {
        let title_lower = title.to_lowercase();
        if !tail_lower.is_empty()
            && (!title_lower.contains(&tail_lower) || title_lower == tail_lower)
        {
            continue;
        }
        let use_hashes = "#".repeat((*lvl as usize).clamp(1, 4));
        push_unique(
            &mut out,
            &mut seen_inserts,
            EditorSuggestion {
                label: title.clone(),
                detail: words.tr_with("md-heading-in-document", &[("n", &lvl.to_string())]),
                insert: format!("{use_hashes} {title}"),
                cursor_offset: None,
                icon: heading_icon(*lvl as usize),
                action: SuggestionAction::InsertText,
            },
        );
    }

    // 3. Context-aware ISO/SAE 21434 TARA section headers.
    let template_prefix = if hashes == 1 && tail_lower.is_empty() {
        "##"
    } else {
        &prefix
    };
    let template_level = template_prefix.len();
    let tara_hint = words.tr_with("md-heading-tara", &[("n", &template_level.to_string())]);
    for title in TARA_HEADER_TEMPLATES {
        let title = words.tr(title);
        let title_lower = title.to_lowercase();
        if !tail_lower.is_empty()
            && (!title_lower.contains(&tail_lower) || title_lower == tail_lower)
        {
            continue;
        }
        push_unique(
            &mut out,
            &mut seen_inserts,
            EditorSuggestion {
                insert: format!("{template_prefix} {title}"),
                label: title,
                detail: tara_hint.clone(),
                cursor_offset: None,
                icon: heading_icon(template_level),
                action: SuggestionAction::InsertText,
            },
        );
    }

    out.truncate(8);
    out
}

fn heading_label(level: usize, words: &Catalog) -> String {
    words.tr_with("md-heading-level", &[("n", &level.to_string())])
}

fn heading_icon(level: usize) -> &'static str {
    match level {
        1 => "heading-1",
        2 => "heading-2",
        3 => "heading-3",
        _ => "hash",
    }
}

struct SlashEntry {
    label: String,
    /// English search words; they work in every language of the window.
    aliases: &'static str,
    insert: String,
    /// The catalog id of the hint.
    detail: &'static str,
    cursor_offset: Option<usize>,
    icon: &'static str,
    action: SuggestionAction,
}

fn suggest_slash_completions(query: &str, words: &Catalog) -> Vec<EditorSuggestion> {
    let q = query.trim().to_lowercase();
    let column = words.tr("md-table-column");
    let entries = [
        SlashEntry {
            label: heading_label(1, words),
            aliases: "h1 title #",
            insert: "# ".to_owned(),
            detail: "md-slash-heading-1-hint",
            cursor_offset: None,
            icon: "heading-1",
            action: SuggestionAction::InsertText,
        },
        SlashEntry {
            label: heading_label(2, words),
            aliases: "h2 section ##",
            insert: "## ".to_owned(),
            detail: "md-slash-heading-2-hint",
            cursor_offset: None,
            icon: "heading-2",
            action: SuggestionAction::InsertText,
        },
        SlashEntry {
            label: heading_label(3, words),
            aliases: "h3 subsection ###",
            insert: "### ".to_owned(),
            detail: "md-slash-heading-3-hint",
            cursor_offset: None,
            icon: "heading-3",
            action: SuggestionAction::InsertText,
        },
        SlashEntry {
            label: words.tr("md-slash-bullets"),
            aliases: "bullet ul list -",
            insert: "- ".to_owned(),
            detail: "md-slash-bullets-hint",
            cursor_offset: None,
            icon: "list",
            action: SuggestionAction::InsertText,
        },
        SlashEntry {
            label: words.tr("md-numbers"),
            aliases: "number ol ordered 1.",
            insert: "1. ".to_owned(),
            detail: "md-slash-numbers-hint",
            cursor_offset: None,
            icon: "list-ordered",
            action: SuggestionAction::InsertText,
        },
        SlashEntry {
            label: words.tr("md-checklist"),
            aliases: "todo task checkbox",
            insert: "- [ ] ".to_owned(),
            detail: "md-slash-checklist-hint",
            cursor_offset: None,
            icon: "list-todo",
            action: SuggestionAction::InsertText,
        },
        SlashEntry {
            label: words.tr("md-slash-quote"),
            aliases: "quote callout note >",
            insert: "> ".to_owned(),
            detail: "md-slash-quote-hint",
            cursor_offset: None,
            icon: "quote",
            action: SuggestionAction::InsertText,
        },
        SlashEntry {
            label: words.tr("md-slash-code"),
            aliases: "code fence snippet ```",
            insert: "```\n\n```".to_owned(),
            detail: "md-slash-code-hint",
            cursor_offset: Some(4),
            icon: "code",
            action: SuggestionAction::InsertText,
        },
        SlashEntry {
            label: words.tr("md-table"),
            aliases: "table grid columns",
            insert: format!("| {column} | {column} |\n| --- | --- |\n|  |  |"),
            detail: "md-slash-table-hint",
            cursor_offset: Some(2),
            icon: "table",
            action: SuggestionAction::InsertText,
        },
        SlashEntry {
            label: words.tr("md-slash-divider"),
            aliases: "divider hr rule ---",
            insert: "---".to_owned(),
            detail: "md-slash-divider-hint",
            cursor_offset: None,
            icon: "minus",
            action: SuggestionAction::InsertText,
        },
        SlashEntry {
            label: words.tr("md-slash-mention"),
            aliases: "mention link @ element",
            insert: "@".to_owned(),
            detail: "md-slash-mention-hint",
            cursor_offset: None,
            icon: "at-sign",
            action: SuggestionAction::OpenMention,
        },
        SlashEntry {
            label: words.tr("md-format"),
            aliases: "format weavon tidy clean",
            insert: String::new(),
            detail: "md-slash-format-hint",
            cursor_offset: None,
            icon: "sparkles",
            action: SuggestionAction::FormatDocument,
        },
    ];

    entries
        .into_iter()
        .map(|e| {
            let item = EditorSuggestion {
                label: e.label,
                detail: words.tr(e.detail),
                insert: e.insert,
                cursor_offset: e.cursor_offset,
                icon: e.icon,
                action: e.action,
            };
            (e.aliases, item)
        })
        .filter(|(aliases, item)| {
            q.is_empty()
                || item.label.to_lowercase().contains(&q)
                || aliases.contains(&q)
                || item.detail.to_lowercase().contains(&q)
        })
        .map(|(_, item)| item)
        .take(8)
        .collect()
}

#[cfg(test)]
mod block_and_suggestion_tests {
    use super::*;
    use crate::i18n::Language;

    #[test]
    fn split_and_join_blocks_preserves_fenced_code_with_blank_lines() {
        let doc = "## Overview\n\nFirst paragraph.\n\n```rust\nfn a() {}\n\nfn b() {}\n```\n\n- item 1\n- item 2";
        let blocks = split_markdown_blocks(doc);
        assert_eq!(blocks.len(), 4);
        assert_eq!(blocks[0], "## Overview");
        assert_eq!(blocks[1], "First paragraph.");
        assert_eq!(blocks[2], "```rust\nfn a() {}\n\nfn b() {}\n```");
        assert_eq!(blocks[3], "- item 1\n- item 2");
        assert_eq!(join_markdown_blocks(&blocks), doc);
        assert_eq!(block_kind(&blocks[0]), MarkdownBlockKind::Heading2);
        assert_eq!(block_kind(&blocks[2]), MarkdownBlockKind::CodeFence);
        assert_eq!(block_kind(&blocks[3]), MarkdownBlockKind::BulletList);
    }

    #[test]
    fn extract_headings_skips_code_fences_and_deduplicates() {
        let doc = "# Title\n\n```\n## Not a heading\n```\n\n## Scope\n\n## scope\n\n### Details";
        let headings = extract_headings(doc);
        assert_eq!(
            headings,
            vec![
                (1, "Title".to_owned()),
                (2, "Scope".to_owned()),
                (3, "Details".to_owned()),
            ]
        );
    }

    #[test]
    fn suggestion_query_detects_heading_and_slash_triggers() {
        assert_eq!(
            suggestion_query("#", 1),
            Some((SuggestionTrigger::Heading, 0..1, "#"))
        );
        assert_eq!(
            suggestion_query("## ov", 5),
            Some((SuggestionTrigger::Heading, 0..5, "## ov"))
        );
        assert_eq!(suggestion_query("#nospace", 8), None);
        assert_eq!(
            suggestion_query("/todo", 5),
            Some((SuggestionTrigger::Slash, 0..5, "todo"))
        );
        assert_eq!(
            suggestion_query("See /h2", 7),
            Some((SuggestionTrigger::Slash, 4..7, "h2"))
        );
        assert_eq!(suggestion_query("https://example.com", 19), None);
    }

    #[test]
    fn suggest_completions_offers_doc_headings_tara_headers_and_slash_commands() {
        let words = Catalog::load(Language::En);
        let doc_headings = vec![(2, "Gateway Architecture".to_owned())];
        let heading_items =
            suggest_completions(SuggestionTrigger::Heading, "## ov", &doc_headings, &words);
        assert!(
            heading_items.iter().any(|s| s.insert == "## Item Overview"),
            "expected TARA Item Overview suggestion, got {heading_items:?}"
        );
        let doc_match =
            suggest_completions(SuggestionTrigger::Heading, "## gate", &doc_headings, &words);
        assert!(
            doc_match
                .iter()
                .any(|s| s.insert == "## Gateway Architecture"),
            "expected existing document heading match, got {doc_match:?}"
        );

        let slash_items =
            suggest_completions(SuggestionTrigger::Slash, "todo", &doc_headings, &words);
        assert_eq!(slash_items.len(), 1);
        assert_eq!(slash_items[0].insert, "- [ ] ");
    }

    #[test]
    fn a_japanese_window_suggests_japanese_titles_and_blocks() {
        let words = Catalog::load(Language::Ja);
        let titles = suggest_completions(SuggestionTrigger::Heading, "## 概要", &[], &words);
        assert_eq!(titles.len(), 1);
        assert_eq!(titles[0].insert, "## アイテムの概要");
        // Both the Japanese label and the English search word find the block.
        for query in ["チェック", "todo"] {
            let blocks = suggest_completions(SuggestionTrigger::Slash, query, &[], &words);
            assert_eq!(blocks.len(), 1, "{query}");
            assert_eq!(blocks[0].insert, "- [ ] ");
        }
    }
}
