//! The one TARA of the end-to-end release test (job 241): an empty
//! ISO/SAE 21434 project taken through the item definition, assets, damage
//! scenarios, threats, attack trees, risk, treatment, controls, goals and
//! claims with the `Edit`s the workbench sends. The workbench test drives it
//! through the window on a local folder (`aegis-workbench/tests/release_e2e.rs`),
//! the server test through two users' sessions (`release_e2e_server.rs`).

// Each of the two tests uses a different part of this module.
#![allow(dead_code)]

use aegis_client::commands::{Edit, TREATMENTS};
use aegis_client::diagram::{item_diagram_source, set_item_diagram_edits};
use aegis_client::i18n::{Catalog, Language};
use aegis_model::{
    AssetId, AssumptionId, ClaimId, ComponentId, ControlId, ControlStatus, DamageId, DataFlowId,
    ElementId, ElementKind, ElementRef, GateKind, GoalId, InterfaceId, ItemRef, NodeId, Project,
    RiskLevel, RiskTreatment, ThreatId, TreeId, TrustBoundaryId,
};

/// Who applies the edits: the workbench window or a server session.
pub trait Driver {
    /// Applies `edit` as the user would; fails the test when it is refused.
    fn edit(&mut self, edit: Edit);
    /// The project as the user now sees it.
    fn project(&mut self) -> Project;
}

pub const ITEM: &str = "Telematics control unit that unlocks the car from the owner's phone.";
pub const ITEM_JA: &str = "オーナーのスマートフォンから車両を解錠するテレマティクス制御ユニット。";
pub const SCOPE: &str = "Remote unlock and over-the-air updates; the backend is out of scope.";
pub const SCOPE_JA: &str = "遠隔解錠と無線アップデートが対象。バックエンドは対象外。";
pub const SKETCH: &str = "graph LR\n  Phone -->|unlock| TCU\n  TCU -->|CAN| Gateway";
pub const TCU: &str = "Telematics control unit";
pub const GATEWAY: &str = "Central gateway";
pub const UNLOCK: &str = "Unlock command";
pub const FIRMWARE: &str = "TCU firmware";
pub const THEFT: &str = "Vehicle stolen from the driveway";
pub const STRANDED: &str = "Vehicle cannot be started";
pub const SPOOF: &str = "Spoofed unlock command";
pub const FLASH: &str = "Malicious TCU firmware";
pub const SECOC: &str = "Authenticated unlock messages";
pub const SECURE_BOOT: &str = "Secure boot of the TCU";
pub const GOAL: &str = "Only the owner's phone can unlock the car";
pub const CLAIM: &str = "The OEM backend signs every firmware image";
pub const BACKEND: &str = "The OEM backend is operated securely";

const REPLAY: &str = "Replay a recorded unlock request";
const FORGE: &str = "Forge an unlock request with a leaked key";
const PUSH: &str = "Push a crafted update through the backend";
const OPEN: &str = "Open the TCU housing";
const WRITE: &str = "Write the flash over the debug port";

/// The flash tree as typed in the tree's text editor.
const FLASH_OUTLINE: &str = "OR Run modified firmware on the TCU
  - Push a crafted update through the backend
  SEQ Reflash the TCU on the bench
    - Open the TCU housing
    - Write the flash over the debug port";

/// The ids the test checks after a save, a reopen or another user's view.
#[derive(Clone, Copy, Debug)]
pub struct Tara {
    pub system: ElementId,
    pub tcu: ComponentId,
    pub gateway: ComponentId,
    pub cellular: InterfaceId,
    pub can: InterfaceId,
    pub unlock: AssetId,
    pub firmware: AssetId,
    pub theft: DamageId,
    pub stranded: DamageId,
    pub spoof: ThreatId,
    pub flash: ThreatId,
    pub spoof_tree: TreeId,
    pub flash_tree: TreeId,
    pub secoc: ControlId,
    pub secure_boot: ControlId,
    pub backend: AssumptionId,
    pub goal: GoalId,
    pub claim: ClaimId,
}

/// The position of `key` among `keys`, as edits name choices.
fn at<'a>(keys: impl Iterator<Item = Option<&'a str>>, key: &str) -> usize {
    keys.enumerate()
        .find_map(|(i, k)| (k == Some(key)).then_some(i))
        .unwrap_or_else(|| panic!("the methodology has no {key}"))
}

fn treatment(t: RiskTreatment) -> Option<usize> {
    TREATMENTS.iter().position(|x| *x == t)
}

/// The node of `tree` labelled `label`.
pub fn node(p: &Project, tree: TreeId, label: &str) -> NodeId {
    let t = p
        .attack_tree_idx(&tree)
        .and_then(|i| p.attack_tree(i))
        .expect("tree");
    t.iter()
        .find(|(_, _, n)| n.label() == label)
        .map(|(_, id, _)| id)
        .unwrap_or_else(|| panic!("no node {label}"))
}

fn root(p: &Project, tree: TreeId) -> NodeId {
    let t = p
        .attack_tree_idx(&tree)
        .and_then(|i| p.attack_tree(i))
        .expect("tree");
    t.id_of(t.root()).expect("root id")
}

/// Builds the TARA through `d`, step by step in the order of the TARA
/// process, and returns its ids.
pub fn build(d: &mut impl Driver) -> Tara {
    let start = d.project();
    assert_eq!(start.methodology().key(), "iso21434-r155");
    assert_eq!(start.assets().count(), 0, "starts from an empty project");
    let m = std::sync::Arc::clone(start.methodology());
    let property = |k| at(m.properties().map(|p| m.property_key(p)), k);
    let category = |k| at(m.impact_categories().map(|c| m.impact_category_key(c)), k);
    let level = |c: &str, k| {
        let cat = m.impact_category(c).expect("impact category");
        at(m.levels(cat).map(|l| m.level_key(cat, l)), k)
    };
    let likelihood = |k| at(m.feasibility_levels().map(|(_, k, _)| Some(k)), k);
    let attack = |k| at(m.attack_types().map(|t| m.attack_type_key(t)), k);
    let attacker = |k| at(m.attacker_types().map(|t| m.attacker_type_key(t)), k);

    // Item definition: texts in English and Japanese, the sketch, the
    // system with its parts, a function and an assumption.
    d.edit(Edit::SetProjectLanguages {
        langs: vec!["en".into(), "ja".into()],
    });
    for (target, en, ja) in [
        (ElementRef::ItemDescription, ITEM, ITEM_JA),
        (ElementRef::ItemScope, SCOPE, SCOPE_JA),
    ] {
        d.edit(Edit::SetDescription {
            target,
            text: en.into(),
        });
        d.edit(Edit::SetDescriptionTranslation {
            target,
            lang: "ja".into(),
            text: ja.into(),
        });
    }
    for edit in set_item_diagram_edits(&d.project(), SKETCH, &Catalog::load(Language::En)) {
        d.edit(edit);
    }
    let system = ElementId::new_v7();
    d.edit(Edit::AddSystem {
        id: system,
        name: "Telematics".into(),
    });
    let (tcu, gateway) = (ComponentId::new_v7(), ComponentId::new_v7());
    for (id, name) in [(tcu, TCU), (gateway, GATEWAY)] {
        d.edit(Edit::AddSystemComponent {
            id,
            name: name.into(),
            system: Some(system),
        });
    }
    let (cellular, can) = (InterfaceId::new_v7(), InterfaceId::new_v7());
    for (id, name, component, kind) in [
        (cellular, "Cellular modem", tcu, "cellular"),
        (can, "Body CAN", gateway, "can"),
    ] {
        d.edit(Edit::AddInterface {
            id,
            name: name.into(),
            component,
            kind: at(m.interface_kinds().map(|k| m.interface_kind_key(k)), kind),
        });
    }
    d.edit(Edit::AddDataFlow {
        id: DataFlowId::new_v7(),
        name: "Unlock request".into(),
        from: tcu,
        to: gateway,
        interface: Some(can),
    });
    d.edit(Edit::AddTrustBoundaryAround {
        id: TrustBoundaryId::new_v7(),
        name: "Vehicle perimeter".into(),
        components: vec![tcu, gateway],
    });
    d.edit(Edit::AddFunction {
        id: ElementId::new_v7(),
        name: "Remote unlock".into(),
        component: Some(tcu),
    });
    let backend = AssumptionId::new_v7();
    d.edit(Edit::AddAssumption {
        id: backend,
        name: BACKEND.into(),
        holds: true,
    });

    // Assets on the TCU.
    let (unlock, firmware) = (AssetId::new_v7(), AssetId::new_v7());
    for (id, name, props) in [
        (unlock, UNLOCK, ["integrity", "authenticity"]),
        (firmware, FIRMWARE, ["integrity", "availability"]),
    ] {
        d.edit(Edit::AddAssetBound {
            id,
            name: name.into(),
            properties: props.iter().map(|p| property(p)).collect(),
            component: tcu,
        });
    }

    // Damage scenarios with rated impact and a reason.
    let (theft, stranded) = (DamageId::new_v7(), DamageId::new_v7());
    for (id, name, ratings, why) in [
        (
            theft,
            THEFT,
            &[("financial", "severe"), ("privacy", "moderate")][..],
            "The car is gone and the owner's trips are exposed.",
        ),
        (
            stranded,
            STRANDED,
            &[("operational", "major")][..],
            "The owner cannot use the car until a workshop reflashes it.",
        ),
    ] {
        d.edit(Edit::AddDamage {
            id,
            name: name.into(),
        });
        for &(c, l) in ratings {
            d.edit(Edit::SetImpact {
                damage: id,
                category: category(c),
                level: Some(level(c, l)),
            });
        }
        d.edit(Edit::SetImpactRationale {
            damage: id,
            text: why.into(),
        });
    }

    // Threat scenarios linked to their damage.
    let (spoof, flash) = (ThreatId::new_v7(), ThreatId::new_v7());
    for (id, name, asset, kind, damages) in [
        (spoof, SPOOF, unlock, "spoofing", &[theft][..]),
        (flash, FLASH, firmware, "tampering", &[stranded, theft][..]),
    ] {
        d.edit(Edit::AddThreat {
            id,
            name: name.into(),
            asset,
            category: at(
                m.threat_categories().map(|c| m.threat_category_key(c)),
                kind,
            ),
        });
        for &damage in damages {
            d.edit(Edit::LinkDamage {
                threat: id,
                damage,
                linked: true,
            });
        }
    }

    // Attack trees: one built node by node, one typed as an outline; every
    // step is rated.
    let spoof_tree = TreeId::new_v7();
    d.edit(Edit::NewTree {
        id: spoof_tree,
        root: "Unlock the car without the owner's phone".into(),
        threat: Some(spoof),
    });
    let top = root(&d.project(), spoof_tree);
    for label in [REPLAY, FORGE] {
        d.edit(Edit::AddTreeChild {
            tree: spoof_tree,
            parent: top,
            id: NodeId::new_v7(),
            gate: None,
            label: label.into(),
        });
    }
    let flash_tree = TreeId::new_v7();
    d.edit(Edit::NewTree {
        id: flash_tree,
        root: "Run modified firmware on the TCU".into(),
        threat: Some(flash),
    });
    d.edit(Edit::ReplaceTree {
        tree: flash_tree,
        outline: FLASH_OUTLINE.into(),
    });
    let p = d.project();
    let steps = [
        (
            spoof_tree,
            REPLAY,
            ItemRef::Interface(cellular),
            "remote-network",
            "remote-hacker",
            "high",
        ),
        (
            spoof_tree,
            FORGE,
            ItemRef::Interface(cellular),
            "remote-network",
            "organised-crime",
            "medium",
        ),
        (
            flash_tree,
            PUSH,
            ItemRef::Interface(cellular),
            "remote-network",
            "organised-crime",
            "low",
        ),
        (
            flash_tree,
            OPEN,
            ItemRef::Component(tcu),
            "physical-tampering",
            "vehicle-owner",
            "high",
        ),
        (
            flash_tree,
            WRITE,
            ItemRef::Component(tcu),
            "firmware-modification",
            "vehicle-owner",
            "medium",
        ),
    ];
    for (tree, label, via, kind, who, rating) in steps {
        let node = node(&p, tree, label);
        d.edit(Edit::SetStepVia {
            tree,
            node,
            via: Some(via),
        });
        d.edit(Edit::SetStepAttackType {
            tree,
            node,
            attack_type: Some(attack(kind)),
        });
        d.edit(Edit::SetStepAttackerType {
            tree,
            node,
            attacker_type: Some(attacker(who)),
        });
        d.edit(Edit::SetStepFeasibility {
            tree,
            node,
            level: Some(likelihood(rating)),
        });
    }
    d.edit(Edit::SetTreeNodeGate {
        tree: spoof_tree,
        node: top,
        gate: GateKind::Or,
    });

    // Risk is computed from the ratings: both threats have one now.
    let p = d.project();
    for threat in [spoof, flash] {
        let risk = p.evaluate_risk(threat).expect("risk");
        assert!(risk.max_risk().is_some(), "{threat} has a risk");
    }

    // Treatment, controls, goals and claims: reduce the spoofing risk with a
    // planned control under a goal; share the firmware risk under a claim
    // that rests on the backend assumption.
    let (secoc, secure_boot) = (ControlId::new_v7(), ControlId::new_v7());
    d.edit(Edit::SetTreatment {
        threat: spoof,
        treatment: treatment(RiskTreatment::Reduce),
    });
    d.edit(Edit::AddControl {
        id: secoc,
        name: SECOC.into(),
    });
    d.edit(Edit::ApplyControl {
        control: secoc,
        target: ItemRef::Interface(cellular),
    });
    for label in [REPLAY, FORGE] {
        d.edit(Edit::SetStepMitigation {
            tree: spoof_tree,
            node: node(&p, spoof_tree, label),
            control: secoc,
            level: Some(likelihood("very-low")),
        });
    }
    let goal = GoalId::new_v7();
    d.edit(Edit::AddGoalFor {
        id: goal,
        name: GOAL.into(),
        control: secoc,
    });
    d.edit(Edit::LinkThreatGoal {
        threat: spoof,
        goal,
    });
    d.edit(Edit::SetTreatment {
        threat: flash,
        treatment: treatment(RiskTreatment::Share),
    });
    d.edit(Edit::AddPresetSetting {
        id: secure_boot,
        kind: at(
            m.control_kinds().map(|k| m.control_kind_key(k)),
            "secure-boot",
        ),
        name: SECURE_BOOT.into(),
        target: ItemRef::Component(tcu),
    });
    let claim = ClaimId::new_v7();
    d.edit(Edit::AddClaimFor {
        id: claim,
        name: CLAIM.into(),
        assumption: backend,
    });
    d.edit(Edit::SetThreatClaim {
        threat: flash,
        claim: Some(claim),
    });

    let tara = Tara {
        system,
        tcu,
        gateway,
        cellular,
        can,
        unlock,
        firmware,
        theft,
        stranded,
        spoof,
        flash,
        spoof_tree,
        flash_tree,
        secoc,
        secure_boot,
        backend,
        goal,
        claim,
    };
    // The planned control lowers the spoofing risk in the residual column
    // only.
    let [(initial, residual), _] = risks(&d.project(), &tara);
    assert!(
        residual < initial,
        "the planned control lowers the residual risk"
    );
    tara
}

/// The initial and residual risk of the two threats, spoofing first.
pub fn risks(p: &Project, t: &Tara) -> [(Option<RiskLevel>, Option<RiskLevel>); 2] {
    [t.spoof, t.flash].map(|threat| {
        let initial = p.evaluate_risk(threat).expect("risk").max_risk();
        let residual = p
            .evaluate_residual_risk(threat)
            .expect("residual")
            .max_risk();
        (initial, residual)
    })
}

/// Checks that `p` holds the whole TARA `build` made.
pub fn check(p: &Project, t: &Tara) {
    assert_eq!(p.methodology().key(), "iso21434-r155");
    // Item definition.
    assert_eq!(p.description(ElementRef::ItemDescription), Some(ITEM));
    assert_eq!(
        p.description_translation(ElementRef::ItemDescription, "ja"),
        Some(ITEM_JA)
    );
    assert_eq!(p.description(ElementRef::ItemScope), Some(SCOPE));
    assert_eq!(
        p.description_translation(ElementRef::ItemScope, "ja"),
        Some(SCOPE_JA)
    );
    assert_eq!(item_diagram_source(p), SKETCH);
    let components: Vec<_> = p.components().map(|(_, id, c)| (id, c.name())).collect();
    assert_eq!(components, [(t.tcu, TCU), (t.gateway, GATEWAY)]);
    let interfaces: Vec<_> = p.interfaces().map(|(_, id, _)| id).collect();
    assert_eq!(interfaces, [t.cellular, t.can]);
    assert_eq!(p.data_flows().count(), 1);
    assert_eq!(p.trust_boundaries().count(), 1);
    assert_eq!(p.elements(ElementKind::Function).count(), 1);
    let assumptions: Vec<_> = p.assumptions().map(|(_, id, _)| id).collect();
    assert_eq!(assumptions, [t.backend]);
    // Assets and damage.
    let assets: Vec<_> = p.assets().map(|(_, id, a)| (id, a.name())).collect();
    assert_eq!(assets, [(t.unlock, UNLOCK), (t.firmware, FIRMWARE)]);
    let damage: Vec<_> = p
        .damage_scenarios()
        .map(|(_, id, d)| (id, d.name()))
        .collect();
    assert_eq!(damage, [(t.theft, THEFT), (t.stranded, STRANDED)]);
    // Threats, their trees and decisions.
    let threats: Vec<_> = p.threat_scenarios().collect();
    assert_eq!(threats.len(), 2);
    let (_, spoof_id, spoof) = threats[0];
    let (_, flash_id, flash) = threats[1];
    assert_eq!((spoof_id, spoof.name()), (t.spoof, SPOOF));
    assert_eq!((flash_id, flash.name()), (t.flash, FLASH));
    assert_eq!(spoof.damages().len(), 1);
    assert_eq!(flash.damages().len(), 2);
    for (threat, tree, nodes) in [(spoof, t.spoof_tree, 3), (flash, t.flash_tree, 5)] {
        let idx = p.attack_tree_idx(&tree).expect("tree");
        assert_eq!(threat.attack_tree(), Some(idx));
        assert_eq!(p.attack_tree(idx).expect("tree").len(), nodes);
    }
    assert_eq!(spoof.treatment(), Some(RiskTreatment::Reduce));
    assert_eq!(flash.treatment(), Some(RiskTreatment::Share));
    // Controls, goals and claims.
    let controls: Vec<_> = p
        .security_controls()
        .map(|(i, id, c)| (i, id, c.name(), c.status()))
        .collect();
    assert_eq!(controls.len(), 2);
    let (secoc_idx, secoc_id, secoc_name, _) = controls[0];
    assert_eq!((secoc_id, secoc_name), (t.secoc, SECOC));
    assert_eq!((controls[1].1, controls[1].2), (t.secure_boot, SECURE_BOOT));
    let goals: Vec<_> = p.cybersecurity_goals().collect();
    assert_eq!(goals.len(), 1);
    let (goal_idx, goal_id, goal) = goals[0];
    assert_eq!((goal_id, goal.name()), (t.goal, GOAL));
    assert_eq!(goal.controls(), [secoc_idx]);
    assert_eq!(spoof.goals(), [goal_idx]);
    let claims: Vec<_> = p.cybersecurity_claims().collect();
    assert_eq!(claims.len(), 1);
    let (claim_idx, claim_id, claim) = claims[0];
    assert_eq!((claim_id, claim.name()), (t.claim, CLAIM));
    assert_eq!(claim.assumptions().len(), 1);
    assert_eq!(flash.claim(), Some(claim_idx));
    // Risk: every threat has one, and no control raises it.
    for (initial, residual) in risks(p, t) {
        assert!(initial.is_some());
        assert!(residual <= initial);
    }
}

/// The status of `control` in `p`.
pub fn control_status(p: &Project, control: ControlId) -> ControlStatus {
    p.security_controls()
        .find(|(_, id, _)| *id == control)
        .map(|(_, _, c)| c.status())
        .expect("control")
}

/// The text of a PDF as poppler's `pdftotext` reads it, with all whitespace
/// removed; `None` when poppler is not installed and `required` is false.
/// Another `pdftotext` (xpdf's, which Git for Windows ships) is skipped the
/// same way: it cannot read standard input and the checks expect poppler.
pub fn pdf_text(pdf: &[u8], required: bool) -> Option<String> {
    use std::io::Write as _;
    use std::process::{Command, Stdio};
    let poppler = Command::new("pdftotext").arg("-v").output().is_ok_and(|o| {
        let banner = [o.stdout, o.stderr].concat();
        String::from_utf8_lossy(&banner).contains("Poppler")
    });
    if !poppler {
        assert!(!required, "poppler's pdftotext is missing (poppler-utils)");
        eprintln!("poppler's pdftotext is not installed: skipping the PDF text checks");
        return None;
    }
    let mut child = Command::new("pdftotext")
        .args(["-enc", "UTF-8", "-", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("pdftotext");
    child
        .stdin
        .take()
        .expect("stdin")
        .write_all(pdf)
        .expect("write");
    let out = child.wait_with_output().expect("pdftotext");
    assert!(
        out.status.success(),
        "pdftotext refused the PDF: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let text = String::from_utf8(out.stdout).expect("UTF-8");
    Some(squeeze(&text))
}

fn squeeze(text: &str) -> String {
    text.split_whitespace().collect()
}

/// Every cell of every sheet of an `.xlsx` file, one per line.
pub fn cells(xlsx: &[u8]) -> String {
    let book = aegis_client::excel::read_workbook(xlsx).expect("workbook");
    let mut all = String::new();
    for sheet in book.sheets {
        all.push_str(&sheet.name);
        for cell in sheet
            .headers
            .iter()
            .chain(sheet.rows.iter().flat_map(|(_, r)| r.iter()))
        {
            all.push('\n');
            all.push_str(cell);
        }
    }
    all
}

/// Whether `text` holds kana or kanji.
pub fn has_japanese(text: &str) -> bool {
    text.chars()
        .any(|c| matches!(c, '\u{3040}'..='\u{30ff}' | '\u{4e00}'..='\u{9fff}'))
}

/// Checks the PDF and Excel reports of the TARA, written once with the
/// report language English and once Japanese. `pdftotext` reads the PDFs
/// where it is installed; `need_text` makes it required.
pub fn check_reports(en: (&[u8], &[u8]), ja: (&[u8], &[u8]), need_text: bool) {
    let ((en_pdf, en_xlsx), (ja_pdf, ja_xlsx)) = (en, ja);
    for pdf in [en_pdf, ja_pdf] {
        assert!(pdf.starts_with(b"%PDF-"), "PDF header");
        assert!(pdf.trim_ascii_end().ends_with(b"%%EOF"), "PDF trailer");
    }
    assert_ne!(en_pdf, ja_pdf, "the Japanese PDF is another document");
    if let (Some(en), Some(ja)) = (pdf_text(en_pdf, need_text), pdf_text(ja_pdf, need_text)) {
        for name in [SPOOF, FLASH, SECOC, GOAL, CLAIM] {
            assert!(en.contains(&squeeze(name)), "the English PDF shows {name}");
            assert!(ja.contains(&squeeze(name)), "the Japanese PDF shows {name}");
        }
        assert!(
            en.contains(&squeeze(ITEM)),
            "the English PDF has the item text"
        );
        assert!(!en.contains(ITEM_JA), "and not its translation");
        assert!(
            ja.contains(ITEM_JA),
            "the Japanese PDF has the item text in Japanese"
        );
        assert!(ja.contains(SCOPE_JA), "and the scope in Japanese");
        for wording in ["Risk before controls", "The worst of", "Methodology pack"] {
            assert!(en.contains(&squeeze(wording)), "the English PDF explains");
            assert!(
                !ja.contains(&squeeze(wording)),
                "the Japanese PDF still says {wording:?}"
            );
        }
    }
    let (en, ja) = (cells(en_xlsx), cells(ja_xlsx));
    for name in [UNLOCK, SPOOF, FLASH, SECOC, GOAL, CLAIM] {
        assert!(en.contains(name), "the English workbook lists {name}");
        assert!(ja.contains(name), "the Japanese workbook lists {name}");
    }
    assert!(!has_japanese(&en), "the English workbook is in English");
    assert!(has_japanese(&ja), "the Japanese workbook is in Japanese");
    for heading in ["対策前リスク", "リスクレジスタ"] {
        assert!(ja.contains(heading), "the Japanese workbook has {heading}");
    }
}
