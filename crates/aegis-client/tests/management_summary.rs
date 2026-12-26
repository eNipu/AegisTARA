use std::sync::Arc;

use aegis_client::i18n::{Catalog, Language};
use aegis_client::report::doc::{Block, Style, report_doc_with_options};
use aegis_client::report::preview::{SummaryReviews, management_summary};
use aegis_client::report::{ReportContext, ReportLanguage, ReportOptions};
use aegis_client::review::threads;
use aegis_client::workspace::Workspace;
use aegis_model::{ComponentId, ElementRef, Methodology, ReviewTarget};
use aegis_proto::{ReviewEntry, ReviewKind};

fn fixture() -> (Workspace, ReportContext) {
    (
        Workspace::empty(Arc::new(Methodology::iso21434_r155().expect("methodology"))),
        ReportContext {
            project: "Gateway".into(),
            user: "Reviewer".into(),
            now_ms: 0,
            seq: 0,
            unsaved: false,
            community: false,
        },
    )
}

fn section<'a>(blocks: &'a [Block], level: u8, title: &str) -> &'a [Block] {
    let start = blocks
        .iter()
        .position(|b| matches!(b, Block::Heading(n, t) if *n == level && t == title))
        .expect("section heading")
        + 1;
    let tail = &blocks[start..];
    let len = tail
        .iter()
        .position(|b| matches!(b, Block::Heading(n, _) if *n <= level))
        .unwrap_or(tail.len());
    &tail[..len]
}

const LANGUAGES: [(ReportLanguage, Language); 2] = [
    (ReportLanguage::English, Language::En),
    (ReportLanguage::Japanese, Language::Ja),
];

#[test]
fn without_reviews_matches_the_executive_summary() {
    let (ws, ctx) = fixture();
    for (language, locale) in LANGUAGES {
        let catalog = Catalog::load(locale);
        let mut opts = ReportOptions::default();
        opts.profile.language = language;
        let doc = report_doc_with_options(&ws, &ctx, &opts);
        let summary = management_summary(&ws, &ctx, language, SummaryReviews::None);
        assert_eq!(
            summary,
            section(&doc.blocks, 2, &catalog.tr("section-executive-summary"))
        );
        let title = catalog.tr("section-review-notes");
        assert!(
            !summary
                .iter()
                .any(|b| matches!(b, Block::Heading(_, t) if *t == title))
        );
    }
}

fn entry(id: &str, thread: &str, kind: ReviewKind, target: ElementRef, text: &str) -> ReviewEntry {
    ReviewEntry {
        entry_id: id.into(),
        thread_id: thread.into(),
        kind: kind as i32,
        target: ReviewTarget::Element(target).to_string(),
        author: "Reviewer".into(),
        text: text.into(),
        ..ReviewEntry::default()
    }
}

#[test]
fn ready_reviews_reuse_the_localized_export_table() {
    use ReviewKind::{Note, Reopen, Resolve};
    let (ws, ctx) = fixture();
    let project = ElementRef::Project;
    let removed = ElementRef::Component(ComponentId::new_v7());
    let threads = threads(&[
        entry("1", "1", Note, project, "Open note"),
        entry("2", "1", Note, project, "Reply to open note"),
        entry("3", "3", Note, project, "Resolved note"),
        entry("4", "3", Resolve, project, ""),
        entry("5", "5", Note, project, "Reopened note"),
        entry("6", "5", Resolve, project, ""),
        entry("7", "5", Reopen, project, ""),
        entry("8", "8", Note, removed, "Note on removed component"),
    ]);
    for (language, locale) in LANGUAGES {
        let catalog = Catalog::load(locale);
        let title = catalog.tr("section-review-notes");
        let mut opts = ReportOptions::default();
        opts.profile.language = language;
        opts.profile.review_notes = true;
        opts.profile.review.clone_from(&threads);
        let doc = report_doc_with_options(&ws, &ctx, &opts);
        let summary = management_summary(&ws, &ctx, language, SummaryReviews::Ready(&threads));
        let review = section(&summary, 3, &title);
        assert_eq!(review, section(&doc.blocks, 2, &title));
        let [Block::Table { rows, .. }] = review else {
            panic!("expected one review table, got {review:?}");
        };
        let has = |text| rows.iter().flatten().any(|cell| cell == text);
        assert!(has("Open note"));
        assert!(has("Reply to open note"));
        assert!(has("Reopened note"));
        assert!(has("Note on removed component"));
        assert!(!has("Resolved note"));
    }
}

#[test]
fn review_status_uses_localized_muted_paragraphs() {
    use ReviewKind::{Note, Resolve};
    let (ws, ctx) = fixture();
    let project = ElementRef::Project;
    let resolved = threads(&[
        entry("1", "1", Note, project, "Resolved note"),
        entry("2", "1", Resolve, project, ""),
    ]);
    for (language, locale) in LANGUAGES {
        let catalog = Catalog::load(locale);
        let title = catalog.tr("section-review-notes");
        for (reviews, message) in [
            (SummaryReviews::Ready(&[]), catalog.tr("review-empty")),
            (SummaryReviews::Ready(&resolved), catalog.tr("review-empty")),
            (SummaryReviews::Loading, catalog.tr("review-loading")),
            (
                SummaryReviews::Unavailable("corrupt record"),
                format!("{}: corrupt record", catalog.tr("review-read-error")),
            ),
        ] {
            let summary = management_summary(&ws, &ctx, language, reviews);
            assert_eq!(
                section(&summary, 3, &title),
                &[Block::Paragraph(message, Style::Muted)]
            );
        }
    }
}
