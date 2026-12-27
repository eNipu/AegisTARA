//! Pictures in the PDF and Word reports: what they show, and that a figure
//! somebody else made cannot stop an export (SEC-20).

use std::sync::Arc;
use std::time::{Duration, Instant};

use aegis_client::report::{
    Block, FigureAttachment, ReportBranding, ReportContext, ReportDoc, ReportOptions,
    ReportProfile, Style, report_doc_with_options, report_docx, report_pdf_with_options,
};
use aegis_client::workspace::{Origin, Workspace};
use aegis_model::Methodology;

use crate::zip::unzip;

const DIAGRAM: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 800 300">
<defs><marker id="a" markerWidth="8" markerHeight="8" refX="7" refY="4" orient="auto"><path d="M0,0 L8,4 L0,8 z" fill="#1e293b"/></marker></defs>
<rect x="20" y="100" width="180" height="100" rx="12" fill="#dbeafe" stroke="#1e40af" stroke-width="2"/>
<text x="110" y="155" text-anchor="middle" font-family="Arial" font-size="20">Gateway</text>
<path d="M200,150 C300,60 400,60 560,150" fill="none" stroke="#1e293b" stroke-width="3" marker-end="url(#a)"/>
<text x="380" y="70" text-anchor="middle" font-size="18" font-weight="bold">CAN_FD bus</text>
<rect x="565" y="100" width="215" height="100" rx="12" fill="#dcfce7" stroke="#166534" stroke-width="2"/>
<text x="672" y="155" text-anchor="middle" font-size="20">ブレーキECU</text></svg>"##;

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

fn figure(caption: &str, bytes: &[u8]) -> FigureAttachment {
    FigureAttachment {
        figure_id: "0196ed00-0000-7000-8000-000000000001".into(),
        caption: caption.into(),
        target: String::new(),
        media_type: "image/svg+xml".into(),
        width_px: 800,
        height_px: 300,
        size_bytes: bytes.len() as u64,
        updated_by: "mira".into(),
        updated_at_ms: 1_792_956_600_000,
        data: bytes.to_vec(),
    }
}

fn options(figures: Vec<FigureAttachment>, logo: Option<Vec<u8>>) -> ReportOptions {
    ReportOptions {
        profile: ReportProfile {
            figures,
            branding: ReportBranding {
                logo,
                ..ReportBranding::default()
            },
            ..ReportProfile::default()
        },
        baseline_project: None,
    }
}

/// The report in both formats.
fn export(opts: &ReportOptions) -> (Vec<u8>, Vec<u8>) {
    let (ws, ctx) = (workspace(), context());
    let pdf = report_pdf_with_options(&ws, &ctx, opts).expect("a PDF");
    let word = report_docx(&report_doc_with_options(&ws, &ctx, opts)).expect("a Word file");
    if let Some(folder) = std::env::var_os("AEGIS_KEEP_REPORTS") {
        let folder = std::path::PathBuf::from(folder);
        std::fs::write(folder.join("report.pdf"), &pdf).expect("keeps the PDF");
        std::fs::write(folder.join("report.docx"), &word).expect("keeps the Word file");
    }
    (pdf, word)
}

fn part(word: &[u8], name: &str) -> String {
    let files = unzip(word);
    let (_, bytes) = files.iter().find(|(n, _)| n == name).expect("the part");
    String::from_utf8(bytes.clone()).expect("text")
}

#[test]
fn the_word_report_holds_the_logo_the_figures_and_the_attack_trees() {
    let opts = options(
        vec![figure("Network_of_the_car", DIAGRAM.as_bytes())],
        Some(DIAGRAM.as_bytes().to_vec()),
    );
    let (_, word) = export(&opts);
    let pictures = unzip(&word)
        .iter()
        .filter(|(name, bytes)| name.starts_with("word/media/") && bytes.starts_with(b"\x89PNG"))
        .count();
    let text = part(&word, "word/document.xml");
    assert_eq!(text.matches("<w:drawing>").count(), pictures);
    assert!(pictures > 3, "logo, figure and trees, got {pictures}");
    assert!(text.contains("Figure: Network_of_the_car"));
    assert!(roxmltree::Document::parse(&text).is_ok());
}

#[test]
fn the_word_report_keeps_every_character_somebody_typed() {
    let texts = [
        "CAN_RX_Buffer and *not bold* `x` $5 [a](https://example.org) ![b](file:///etc/hosts)",
        "# not a heading",
        "| a | b |",
        "<script>&amp; \"quoted\" ブレーキ",
    ];
    let mut blocks = vec![Block::Table {
        headers: vec!["Name".into(), "Text".into()],
        rows: texts.map(|t| vec!["cell".into(), t.into()]).to_vec(),
    }];
    blocks.extend(texts.map(|t| Block::Paragraph(t.into(), Style::Normal)));
    let word = report_docx(&ReportDoc {
        title: "Text".into(),
        watermark: "Confidential_mark".into(),
        language: "en".into(),
        blocks,
    })
    .expect("a Word file");
    let xml = part(&word, "word/document.xml");
    let tree = roxmltree::Document::parse(&xml).expect("XML");
    let shown: Vec<String> = tree
        .descendants()
        .filter(|n| n.tag_name().name() == "p")
        .map(|p| {
            let texts = p.descendants().filter(|n| n.tag_name().name() == "t");
            texts.filter_map(|n| n.text()).collect()
        })
        .collect();
    for text in texts {
        assert_eq!(shown.iter().filter(|t| *t == text).count(), 2, "{text}");
    }
    assert!(!xml.contains("w:hyperlink"), "typed text is not a link");
    let foot = part(&word, "word/footer1.xml");
    assert!(foot.contains("Confidential_mark") && foot.contains("NUMPAGES"));
}

/// A PNG that claims `side` x `side` pixels and holds `rows` bytes of data.
fn claimed_png(side: u32, data: &[u8]) -> Vec<u8> {
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut chunk = |kind: &[u8], body: &[u8]| {
        let mut crc = flate2::Crc::new();
        crc.update(kind);
        crc.update(body);
        out.extend(u32::try_from(body.len()).expect("small").to_be_bytes());
        out.extend(kind);
        out.extend(body);
        out.extend(crc.sum().to_be_bytes());
    };
    let mut head = Vec::new();
    head.extend(side.to_be_bytes());
    head.extend(side.to_be_bytes());
    head.extend([8, 2, 0, 0, 0]);
    chunk(b"IHDR", &head);
    chunk(b"IDAT", data);
    chunk(b"IEND", &[]);
    out
}

#[test]
fn a_hostile_picture_cannot_stop_the_export() {
    let svg = |body: &str| {
        format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" xmlns:xlink=\"http://www.w3.org/1999/xlink\" viewBox=\"0 0 900 900\">{body}</svg>"
        )
        .into_bytes()
    };
    // Ten groups that each show the one before ten times: 10^10 shapes.
    let copies: String = (1..11)
        .map(|i| {
            let uses = format!("<use xlink:href=\"#g{}\"/>", i - 1).repeat(10);
            format!("<g id=\"g{i}\">{uses}</g>")
        })
        .collect();
    let masks: String = (1..11)
        .map(|i| {
            let shape = format!(
                "<rect width=\"900\" height=\"900\" fill=\"#fff\" mask=\"url(#m{})\"/>",
                i - 1
            )
            .repeat(10);
            format!("<mask id=\"m{i}\">{shape}</mask>")
        })
        .collect();
    let layers = "<g opacity=\"0.5\"><rect width=\"900\" height=\"900\"/></g>".repeat(20_000);
    let hostile: Vec<(&str, Vec<u8>)> = vec![
        (
            "colour",
            svg("<rect width=\"9\" height=\"9\" fill=\"#é1234\"/>"),
        ),
        (
            "copies",
            svg(&format!(
                "<g id=\"g0\"><rect width=\"9\" height=\"9\"/></g>{copies}<use xlink:href=\"#g10\"/>"
            )),
        ),
        (
            "masks",
            svg(&format!(
                "<mask id=\"m0\"><rect width=\"9\" height=\"9\"/></mask>{masks}<rect width=\"900\" height=\"900\" mask=\"url(#m10)\"/>"
            )),
        ),
        (
            "markers",
            svg(&format!(
                "<marker id=\"m\">{}</marker><g marker-mid=\"url(#m)\"><path d=\"M0,0{}\"/></g>",
                "<circle r=\"1\"/>".repeat(5_000),
                "l1,1".repeat(50_000)
            )),
        ),
        (
            "style sheet",
            svg(&format!(
                "<style>.m{{mask:url(#m10)}}</style><mask id=\"m0\"><rect width=\"9\" height=\"9\"/></mask>{masks}<rect class=\"m\" width=\"900\" height=\"900\"/>"
            )),
        ),
        ("layers", svg(&layers)),
        (
            "itself",
            svg("<g id=\"a\"><use xlink:href=\"#a\"/></g><use xlink:href=\"#a\"/>"),
        ),
        (
            "depth",
            svg(&format!(
                "{}{}",
                "<g>".repeat(50_000),
                "</g>".repeat(50_000)
            )),
        ),
        (
            "dashes",
            svg(
                "<path d=\"M0,0 L900000,900000\" stroke=\"#000\" stroke-width=\"1\" stroke-dasharray=\"0.0001\"/>",
            ),
        ),
        (
            "numbers",
            svg("<rect x=\"1e38\" y=\"-1e38\" width=\"1e38\" height=\"NaN\"/><circle r=\"1e39\"/>"),
        ),
        (
            "huge",
            br#"<svg xmlns="http://www.w3.org/2000/svg" width="1e30" height="1e30"/>"#.to_vec(),
        ),
        (
            "thin",
            br#"<svg xmlns="http://www.w3.org/2000/svg" width="1e9" height="1e-9"/>"#.to_vec(),
        ),
        ("cut", DIAGRAM.as_bytes()[..700].to_vec()),
        (
            "claimed",
            claimed_png(200_000, &[0x78, 0x9c, 0x03, 0, 0, 0, 0, 1]),
        ),
        ("damaged", claimed_png(64, b"not a picture")),
        ("jpeg", vec![0xFF, 0xD8, 0xFF, 0xE0, 0, 4, 1, 2, 0xFF, 0xD9]),
        ("nothing", Vec::new()),
    ];
    std::thread::scope(|threads| {
        for (name, bytes) in &hostile {
            threads.spawn(move || {
                let start = Instant::now();
                let drawing = figure(name, bytes);
                let (_, word) = export(&options(vec![drawing], Some(bytes.clone())));
                assert!(roxmltree::Document::parse(&part(&word, "word/document.xml")).is_ok());
                eprintln!("{name}: {:?}", start.elapsed());
                assert!(
                    start.elapsed() < Duration::from_secs(30),
                    "{name} took too long"
                );
            });
        }
    });
}

#[test]
fn an_svg_reads_no_file_and_no_address() {
    let picture = std::env::temp_dir().join(format!("aegis-secret-{}.png", std::process::id()));
    std::fs::write(&picture, claimed_png(8, &[])).expect("writes");
    let svg = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" xmlns:xlink=\"http://www.w3.org/1999/xlink\" width=\"90\" height=\"90\"><image width=\"90\" height=\"90\" xlink:href=\"{}\"/></svg>",
        picture.display()
    );
    let empty = "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"90\" height=\"90\"></svg>";
    let drawn = |svg: &str| {
        let (_, word) = export(&options(vec![figure("x", svg.as_bytes())], None));
        let files = unzip(&word);
        let name = |n: &str| n.starts_with("word/media/");
        let mut sizes: Vec<Vec<u8>> = files
            .into_iter()
            .filter(|(n, _)| name(n))
            .map(|(_, b)| b)
            .collect();
        sizes.sort();
        sizes
    };
    assert_eq!(drawn(&svg), drawn(empty));
    let _ = std::fs::remove_file(picture);
}
