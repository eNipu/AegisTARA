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
use crate::pages::{palette_elements, selection_visual_id};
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
    /// Human-readable description of the finding.
    pub message: String,
}

/// Formats `text` into canonical Pandoc/GFM Markdown using Weavon's AST-verified
/// formatter (`weavon::fmt::format_markdown`, D45). Preserves document semantics.
///
/// # Errors
///
/// Returns an error string if parsing fails or AST equivalence verification rejects
/// the formatted output.
pub fn format_markdown_text(text: &str) -> Result<String, String> {
    if text.trim().is_empty() {
        return Ok(String::new());
    }
    let mut ctx = weavon::Context::pure();
    let res = weavon::fmt::format_markdown(text, &weavon::fmt::FmtOptions::default(), &mut ctx)
        .map_err(|e| e.to_string())?;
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
    let Ok(doc) = reader.read(
        &weavon::Sources::from_text(text),
        &weavon::ReaderOptions::default(),
        &mut ctx,
    ) else {
        return Vec::new();
    };
    let opts = weavon::lint::LintOptions {
        check_local_files: false,
        ..weavon::lint::LintOptions::default()
    };
    weavon::lint::lint_document(&doc, Some(text), &opts, &mut ctx)
        .into_iter()
        .map(|d| MarkdownDiagnostic {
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
