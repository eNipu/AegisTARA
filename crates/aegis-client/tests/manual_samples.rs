//! Checks for the published bilingual Workbench manual and its sample projects
//! (job 103, slice 103a).

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use aegis_client::folder::WorkspaceFolder;
use aegis_model::{LintSeverity, Methodology, Project};

/// One shipped sample folder and its localized literal names.
struct Sample {
    locale: &'static str,
    folder: &'static str,
    component: &'static str,
    asset: &'static str,
    damage: &'static str,
    threat: &'static str,
}

const SAMPLES: &[Sample] = &[
    Sample {
        locale: "en",
        folder: "ecu",
        component: "Brake ECU",
        asset: "Brake request",
        damage: "Delayed braking",
        threat: "Brake request altered",
    },
    Sample {
        locale: "en",
        folder: "gateway",
        component: "Central gateway",
        asset: "Routing policy",
        damage: "Vehicle messages misrouted",
        threat: "Routing policy altered",
    },
    Sample {
        locale: "en",
        folder: "telematics",
        component: "Telematics unit",
        asset: "Remote status message",
        damage: "Incorrect remote vehicle status",
        threat: "False status message accepted",
    },
    Sample {
        locale: "ja",
        folder: "ecu",
        component: "ブレーキECU",
        asset: "制動要求",
        damage: "制動の遅れ",
        threat: "制動要求の改変",
    },
    Sample {
        locale: "ja",
        folder: "gateway",
        component: "セントラルゲートウェイ",
        asset: "ルーティングポリシー",
        damage: "車両メッセージの誤転送",
        threat: "ルーティングポリシーの改変",
    },
    Sample {
        locale: "ja",
        folder: "telematics",
        component: "テレマティクスユニット",
        asset: "遠隔状態メッセージ",
        damage: "遠隔で確認する車両状態の誤表示",
        threat: "偽の状態メッセージの受理",
    },
];

/// The `docs/manual` directory of this repository.
fn manual_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/manual")
}

fn scratch(tag: &str) -> PathBuf {
    let dir =
        std::env::temp_dir().join(format!("aegis-manual-samples-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    dir
}

fn copy_dir(from: &Path, to: &Path) {
    fs::create_dir_all(to).expect("create scratch folder");
    for entry in fs::read_dir(from).expect("read sample folder") {
        let entry = entry.expect("dir entry");
        let dest = to.join(entry.file_name());
        if entry.file_type().expect("file type").is_dir() {
            copy_dir(&entry.path(), &dest);
        } else {
            fs::copy(entry.path(), &dest).expect("copy file");
        }
    }
}

#[test]
fn shipped_samples_open_and_evaluate() {
    let methodology = Arc::new(Methodology::iso21434_r155().expect("built-in methodology"));
    for sample in SAMPLES {
        let rel = format!("samples/{}/{}/", sample.locale, sample.folder);
        let source = manual_root().join(&rel);
        assert!(
            source.join("aegis.json").is_file(),
            "{rel}: aegis.json is missing"
        );
        let dir = scratch(&format!("{}-{}", sample.locale, sample.folder));
        copy_dir(&source, &dir);
        let (folder, project) = WorkspaceFolder::open(&dir, Arc::clone(&methodology))
            .unwrap_or_else(|err| panic!("{rel}: workspace does not open: {err}"));
        check_sample(&project, sample, &rel);
        drop(folder); // release the folder lock before the scratch cleanup
        fs::remove_dir_all(&dir).expect("remove scratch folder");
    }
}

fn check_sample(project: &Project, sample: &Sample, rel: &str) {
    assert_eq!(project.components().count(), 1, "{rel}: component count");
    assert_eq!(project.assets().count(), 1, "{rel}: asset count");
    assert_eq!(project.damage_scenarios().count(), 1, "{rel}: damage count");
    assert_eq!(project.threat_scenarios().count(), 1, "{rel}: threat count");
    assert_eq!(project.attack_trees().count(), 1, "{rel}: tree count");

    let (_, _, component) = project
        .components()
        .next()
        .unwrap_or_else(|| panic!("{rel}: component"));
    assert_eq!(component.name(), sample.component, "{rel}: component name");
    let (asset_idx, _, asset) = project
        .assets()
        .next()
        .unwrap_or_else(|| panic!("{rel}: asset"));
    assert_eq!(asset.name(), sample.asset, "{rel}: asset name");
    let (damage_idx, _, damage) = project
        .damage_scenarios()
        .next()
        .unwrap_or_else(|| panic!("{rel}: damage"));
    assert_eq!(damage.name(), sample.damage, "{rel}: damage name");
    let (tree_idx, _, _) = project
        .attack_trees()
        .next()
        .unwrap_or_else(|| panic!("{rel}: tree"));
    let (_, threat_id, threat) = project
        .threat_scenarios()
        .next()
        .unwrap_or_else(|| panic!("{rel}: threat"));
    assert_eq!(threat.name(), sample.threat, "{rel}: threat name");

    // The threat links the independently enumerated asset, damage and tree.
    assert_eq!(threat.asset(), asset_idx, "{rel}: threat asset link");
    assert_eq!(
        threat.damages(),
        [damage_idx].as_slice(),
        "{rel}: threat damage links"
    );
    assert_eq!(
        threat.attack_tree(),
        Some(tree_idx),
        "{rel}: threat tree link"
    );

    // The computed risk is populated and the project has no lint errors.
    let risk = project
        .evaluate_risk(threat_id)
        .unwrap_or_else(|err| panic!("{rel}: risk does not evaluate: {err}"));
    assert!(risk.max_risk().is_some(), "{rel}: max risk is populated");
    assert!(
        project
            .lint()
            .iter()
            .all(|f| f.severity() != LintSeverity::Error),
        "{rel}: lint reports no error"
    );
}

#[test]
fn manual_links_and_screenshot_files() {
    let root = manual_root();
    let en = fs::read_to_string(root.join("en.md")).expect("en.md");
    let ja = fs::read_to_string(root.join("ja.md")).expect("ja.md");

    for (doc, locale, other) in [(&en, "en", "ja.md"), (&ja, "ja", "en.md")] {
        assert!(
            doc.contains(&format!("]({other})")),
            "{locale}.md: link to {other}"
        );
        for folder in ["ecu", "gateway", "telematics"] {
            let dest = format!("samples/{locale}/{folder}/");
            assert!(
                doc.contains(&format!("]({dest})")),
                "{locale}.md: link to {dest}"
            );
        }
        for shot in ["start", "overview", "attack-tree"] {
            let dest = format!("screenshots/{locale}/{shot}.png");
            assert!(
                doc.contains(&format!("]({dest})")),
                "{locale}.md: link to {dest}"
            );
        }
        assert!(
            doc.contains("](capture.md)"),
            "{locale}.md: link to capture.md"
        );
    }

    for locale in ["en", "ja"] {
        for folder in ["ecu", "gateway", "telematics"] {
            let sample_root = root.join(format!("samples/{locale}/{folder}"));
            assert!(
                sample_root.join("aegis.json").is_file(),
                "{locale}/{folder}: aegis.json is missing"
            );
        }
    }
    assert!(root.join("capture.md").is_file(), "capture.md is missing");
}

#[test]
#[ignore = "requires genuine EN/JA GUI window captures per docs/manual/capture.md (flagged for owner review in factory/backlog.md)"]
fn manual_screenshot_pngs() {
    let root = manual_root();
    for locale in ["en", "ja"] {
        for shot in ["start", "overview", "attack-tree"] {
            let name = format!("{locale}/{shot}.png");
            let png = root.join(format!("screenshots/{name}"));
            let bytes = fs::read(&png).unwrap_or_else(|err| panic!("{name}: not readable: {err}"));
            check_png(&bytes, &name);
        }
    }
}

/// A PNG signature, an IHDR chunk with positive dimensions, and bytes beyond it.
fn check_png(bytes: &[u8], name: &str) {
    const SIGNATURE: &[u8; 8] = b"\x89PNG\r\n\x1a\n";
    assert!(bytes.len() > 8 + 25, "{name}: no bytes beyond the header");
    assert_eq!(&bytes[..8], SIGNATURE, "{name}: PNG signature");
    assert_eq!(&bytes[12..16], b"IHDR", "{name}: IHDR chunk");
    let width = u32::from_be_bytes(bytes[16..20].try_into().expect("width bytes"));
    let height = u32::from_be_bytes(bytes[20..24].try_into().expect("height bytes"));
    assert!(width > 0 && height > 0, "{name}: positive dimensions");
}
