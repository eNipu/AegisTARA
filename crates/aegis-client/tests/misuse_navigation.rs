use std::sync::Arc;

use aegis_client::commands::Edit;
use aegis_client::explorer::{
    ExplorerIndex, ExplorerKey, ExplorerMode, ExplorerState, Folder, Owner,
};
use aegis_client::i18n::{Catalog, Language};
use aegis_client::pages::process_map;
use aegis_client::palette::{PaletteTarget, entries};
use aegis_client::view::{PageGroup, Selection};
use aegis_client::workspace::{Origin, Workspace};
use aegis_model::{
    AssetId, AttrValue, ElementId, ElementKind, LinkTarget, Methodology, MethodologyDef, Project,
    ThreatId,
};

#[test]
fn pack_visibility_controls_navigation_and_preserves_saved_cases() {
    let catalog = Catalog::load(Language::En);
    let command = PaletteTarget::Command("show-misuse-cases");
    assert!(
        !entries(None, &catalog, false)
            .iter()
            .any(|e| e.target == command)
    );

    let (case, asset, threat) = (ElementId::new_v7(), AssetId::new_v7(), ThreatId::new_v7());
    let folder = ExplorerKey::Folder(Owner::Project, Folder::MisuseCases);
    let target = Selection::MisuseCase(case);
    let child = ExplorerKey::Element(Owner::Project, Folder::MisuseCases, target);
    let name = "Relay the fob";
    let description = "Forward the unlock challenge.";
    for hidden in [false, true] {
        let mut def =
            MethodologyDef::read_pack(Methodology::iso21434_r155_pack().as_bytes()).expect("pack");
        def.hide_misuse_cases = hidden;
        let methodology = Arc::new(Methodology::new(def).expect("methodology"));
        let mut ws = Workspace::empty(Arc::clone(&methodology));
        let apply = |ws: &mut Workspace, edit: Edit| {
            let ops = edit.to_ops(ws.project(), "tester", 1).expect("edit");
            ws.apply(ops, Origin::Edit).expect("apply");
        };
        apply(
            &mut ws,
            Edit::AddMisuseCase {
                id: case,
                name: name.into(),
            },
        );
        let index = |ws: &Workspace| {
            ExplorerIndex::build(ws, methodology.element_names(), &catalog, "Test project")
        };
        let expanded = ExplorerState {
            expanded: [
                ExplorerKey::Root,
                ExplorerKey::Folder(Owner::Project, Folder::Systems),
            ]
            .into_iter()
            .collect(),
            ..ExplorerState::default()
        };
        assert!(
            !index(&ws)
                .rows(&expanded)
                .iter()
                .any(|row| row.key == ExplorerKey::Unassigned)
        );
        for edit in [
            Edit::AddAsset {
                id: asset,
                name: "Receiver".into(),
                properties: (0..methodology.properties().count()).collect(),
            },
            Edit::AddThreat {
                id: threat,
                name: "Spoof unlock".into(),
                asset,
                category: 0,
            },
            Edit::SetMisuseCaseDescription {
                id: case,
                text: description.into(),
            },
            Edit::SetMisuseCaseThreatLink {
                id: case,
                threat,
                linked: true,
            },
        ] {
            apply(&mut ws, edit);
        }

        let ix = index(&ws);
        for mode in [ExplorerMode::Project, ExplorerMode::TaraSteps] {
            let mut state = ExplorerState {
                mode,
                ..ExplorerState::default()
            };
            state
                .expanded
                .extend([ExplorerKey::Root, ExplorerKey::Unassigned, folder]);
            let rows = ix.rows(&state);
            assert_eq!(
                rows.iter().find(|r| r.key == folder).and_then(|r| r.count),
                (!hidden).then_some(1)
            );
            assert!(rows.iter().all(|r| match r.key {
                ExplorerKey::Folder(owner, Folder::MisuseCases)
                | ExplorerKey::Element(owner, Folder::MisuseCases, _) => owner == Owner::Project,
                _ => true,
            }));
            if mode == ExplorerMode::TaraSteps && !hidden {
                let step = rows
                    .iter()
                    .position(|r| r.key == folder)
                    .expect("misuse step");
                assert_eq!(
                    rows[step - 1].key,
                    ExplorerKey::Folder(Owner::Project, Folder::Threats)
                );
            }
            state.filter = name.into();
            let rows = ix.rows(&state);
            assert_eq!(
                rows.iter()
                    .find(|r| r.key == child)
                    .map(|r| r.label.as_str()),
                (!hidden).then_some("MU00 Relay the fob")
            );
        }
        let count = process_map(&ws, 0)
            .into_iter()
            .find(|b| b.group == PageGroup::AssetsThreats)
            .expect("analysis group")
            .count;
        assert_eq!(count, if hidden { 2 } else { 3 });
        let palette = entries(Some(&ws), &catalog, false);
        assert_eq!(
            palette
                .iter()
                .find(|e| e.target == command)
                .map(|e| e.keys.as_str()),
            (!hidden).then_some("")
        );
        assert_eq!(
            palette
                .iter()
                .find(|e| e.target == PaletteTarget::Element(target))
                .map(|e| (e.title.as_str(), e.visual_id.as_str())),
            (!hidden).then_some((name, "MU00"))
        );

        if hidden {
            let files = ws.project().to_workspace_files().expect("save");
            let restored = Project::from_workspace_files(
                files.iter().map(|f| (f.path.as_str(), f.bytes.as_slice())),
                Arc::clone(&methodology),
            )
            .expect("load");
            let element = restored.element(case).expect("saved misuse case");
            assert_eq!(element.kind(), ElementKind::MisuseCase);
            assert_eq!(element.name(), name);
            assert_eq!(
                element.attribute("description"),
                Some(&AttrValue::Text(description.into()))
            );
            assert_eq!(element.links(), &[LinkTarget::Threat(threat)]);
            assert!(restored.threat_scenario_idx(&threat).is_some());
        }
    }
}
