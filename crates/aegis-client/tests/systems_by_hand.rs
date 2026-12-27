//! Everything the window needs to build systems by hand (job 275): the menu
//! of an explorer row, and the values and commands of a system in the
//! inspector.

use std::sync::Arc;

use aegis_client::commands::Edit;
use aegis_client::explorer::{ExplorerKey, Folder, Owner, row_commands};
use aegis_client::i18n::{Catalog, Language};
use aegis_client::properties::{Command, Property, TextField, Value, properties, text_edit};
use aegis_client::systems::{is_external, system_choices};
use aegis_client::view::Selection;
use aegis_client::workspace::{Origin, Workspace};
use aegis_model::{ElementId, ElementRef, Methodology};

fn workspace() -> Workspace {
    Workspace::empty(Arc::new(Methodology::iso21434_r155().expect("builtin")))
}

fn run(ws: &mut Workspace, edit: &Edit) {
    let ops = edit.to_ops(ws.project(), "mira", 1).expect("builds");
    ws.apply(ops, Origin::Edit).expect("applies");
}

/// Runs the command `key` of the menu of `row` and returns what it made.
fn menu(ws: &mut Workspace, row: ExplorerKey, key: &str) -> Option<Selection> {
    let c = commands(ws, row).into_iter().find(|c| c.key == key);
    let c = c.unwrap_or_else(|| panic!("no {key}"));
    run(ws, &c.edit);
    c.then
}

fn commands(ws: &Workspace, row: ExplorerKey) -> Vec<Command> {
    let catalog = Catalog::load(Language::En);
    let list = row_commands(ws.project(), row, &catalog);
    list.into_iter().map(|(_, c)| c).collect()
}

fn property(ws: &Workspace, sel: Selection, key: &str, lang: Language) -> Option<Property> {
    let list = properties(ws.project(), sel, &Catalog::load(lang));
    list.into_iter().find(|p| p.key == key)
}

/// Chooses entry `at` of a property and returns the entries shown after it.
fn choose(ws: &mut Workspace, sel: Selection, key: &str, at: usize) -> Vec<(String, bool)> {
    let items = |ws: &Workspace| match property(ws, sel, key, Language::En).map(|p| p.value) {
        Some(Value::Choice(items) | Value::Toggles(items)) => items,
        other => panic!("{key} is {other:?}"),
    };
    let edit = items(ws)[at].edit.clone();
    run(ws, &edit);
    items(ws).into_iter().map(|i| (i.label, i.on)).collect()
}

fn new_system(ws: &mut Workspace) -> ElementId {
    match menu(ws, ExplorerKey::Root, "cmd-new-system") {
        Some(Selection::System(id)) => id,
        other => panic!("made {other:?}"),
    }
}

#[test]
fn systems_are_added_named_marked_and_removed_without_a_template() {
    let mut ws = workspace();
    let first = new_system(&mut ws);
    let second = new_system(&mut ws);
    let names: Vec<_> = system_choices(ws.project())
        .into_iter()
        .map(|c| c.name)
        .collect();
    assert_eq!(names, ["New System", "New System (2)"]);

    let sel = Selection::System(first);
    let edit = text_edit(ws.project(), sel, TextField::Name, " Brake ").expect("a name");
    run(&mut ws, &edit);
    let shown = property(&ws, sel, "property-name", Language::En).expect("name");
    assert!(matches!(shown.value, Value::Text { text, .. } if text == "Brake"));

    let kinds = choose(&mut ws, sel, "system-kind", 1);
    assert!(is_external(ws.project(), first));
    assert_eq!(
        kinds,
        [
            ("Internal: in full".to_owned(), false),
            ("External: only as context".to_owned(), true)
        ]
    );

    menu(&mut ws, ExplorerKey::System(first), "property-remove");
    assert!(ws.project().element(first).is_none());
    assert!(property(&ws, sel, "property-name", Language::En).is_none());
    assert!(ws.project().element(second).is_some());
}

#[test]
fn a_component_goes_into_a_system_and_out_of_it_again() {
    let mut ws = workspace();
    let row = ExplorerKey::Folder(Owner::Unassigned, Folder::Components);
    let sel = menu(&mut ws, row, "property-add-component").expect("a component");
    assert!(property(&ws, sel, "system", Language::En).is_none());

    let system = new_system(&mut ws);
    let inside = choose(&mut ws, sel, "system", 1);
    assert_eq!(
        inside,
        [
            ("Not set".to_owned(), false),
            ("New System".to_owned(), true)
        ]
    );
    let outside = choose(&mut ws, sel, "system", 0);
    assert_eq!(
        outside,
        [
            ("Not set".to_owned(), true),
            ("New System".to_owned(), false)
        ]
    );

    let made = menu(
        &mut ws,
        ExplorerKey::System(system),
        "property-add-component",
    );
    let Some(Selection::Component(id)) = made else {
        panic!("made {made:?}");
    };
    let p = ws.project();
    let c = p.component_idx(&id).and_then(|i| p.component(i));
    assert_eq!(c.expect("live").system(), Some(system));
}

#[test]
fn a_damage_scenario_is_taken_out_of_a_system_and_put_back() {
    let mut ws = workspace();
    let system = new_system(&mut ws);
    let row = ExplorerKey::Folder(Owner::System(system), Folder::Damage);
    let sel = menu(&mut ws, row, "grid-new-row").expect("a damage scenario");
    let links = |ws: &Workspace| ws.project().element(system).expect("live").links().len();
    assert_eq!(links(&ws), 1);
    let off = choose(&mut ws, sel, "systems", 0);
    assert_eq!(
        (off, links(&ws)),
        (vec![("New System".to_owned(), false)], 0)
    );
    let on = choose(&mut ws, sel, "systems", 0);
    assert_eq!((on, links(&ws)), (vec![("New System".to_owned(), true)], 1));
}

#[test]
fn a_control_limits_one_step_and_starts_without_an_effect() {
    let mut ws = workspace();
    let trees = ExplorerKey::Folder(Owner::Project, Folder::Fragments);
    let Some(Selection::Tree(tree)) = menu(&mut ws, trees, "grid-new-row") else {
        panic!("no tree");
    };
    let controls = ExplorerKey::Folder(Owner::Project, Folder::Controls);
    let made = menu(&mut ws, controls, "grid-new-row");
    let Some(Selection::Control(control)) = made else {
        panic!("made {made:?}");
    };
    let id = aegis_model::NodeId::new_v7();
    let root = {
        let p = ws.project();
        let t = p.attack_tree_idx(&tree).and_then(|i| p.attack_tree(i));
        let t = t.expect("live");
        t.id_of(t.root()).expect("root")
    };
    run(
        &mut ws,
        &Edit::AddTreeChild {
            tree,
            parent: root,
            id,
            label: "Open the case".into(),
            gate: None,
        },
    );
    let step = Selection::TreeNode(tree, id);
    let levels = ws.project().methodology().feasibility_levels().count();

    // A limit for an attack type starts at the top as well.
    let of_control = |ws: &Workspace, key| {
        property(ws, Selection::Control(control), key, Language::En).map(|p| p.value)
    };
    let Some(Value::Choice(kinds)) = of_control(&ws, "rule-add") else {
        panic!("no attack type offered");
    };
    run(&mut ws, &kinds[0].edit);
    let Some(Value::Choice(rule)) = of_control(&ws, "rule-0") else {
        panic!("no rule");
    };
    assert_eq!(rule.iter().position(|i| i.on), Some(levels));
    let limits = |ws: &Workspace| {
        let p = ws.project();
        let t = p.attack_tree_idx(&tree).expect("live");
        let n = p.attack_tree(t).and_then(|t| t.idx_of(&id)).expect("live");
        p.step_mitigations(t, n).len()
    };
    let Some(Value::Choice(free)) = property(&ws, step, "limit-add", Language::En).map(|p| p.value)
    else {
        panic!("no control offered");
    };
    run(&mut ws, &free[0].edit);
    assert!(property(&ws, step, "limit-add", Language::En).is_none());
    let key = format!("limit-{control}");
    let Some(Value::Choice(shown)) = property(&ws, step, &key, Language::En).map(|p| p.value)
    else {
        panic!("no limit shown");
    };
    // The highest level: the limit changes no rating yet.
    assert_eq!(shown.iter().position(|i| i.on), Some(levels));
    choose(&mut ws, step, &key, 1);
    assert_eq!(limits(&ws), 1);
    run(&mut ws, &shown[0].edit);
    assert_eq!(limits(&ws), 0);
}

#[test]
fn a_description_gets_its_text_for_japanese_reports() {
    let mut ws = workspace();
    let row = ExplorerKey::Folder(Owner::Project, Folder::Assets);
    let sel = menu(&mut ws, row, "grid-new-row").expect("an asset");
    let Selection::Asset(id) = sel else {
        panic!("{sel:?}")
    };
    // Without a description there is nothing to translate.
    assert!(property(&ws, sel, "property-japanese", Language::Ja).is_none());
    for (field, text) in [
        (TextField::Description, "Stores the keys"),
        (TextField::Japanese, "鍵を保存する"),
    ] {
        let edit = text_edit(ws.project(), sel, field, text).expect("described");
        run(&mut ws, &edit);
    }
    let target = ElementRef::Asset(id);
    let stored = ws.project().description_translation(target, "ja");
    assert_eq!(stored, Some("鍵を保存する"));
    // Once there is one, an English window shows it too.
    assert!(property(&ws, sel, "property-japanese", Language::En).is_some());
}

#[test]
fn every_row_has_a_menu_in_the_language_of_the_window() {
    let mut ws = workspace();
    let system = new_system(&mut ws);
    let ja = Catalog::load(Language::Ja);
    let words = |row| -> Vec<String> {
        let list = row_commands(ws.project(), row, &ja);
        list.into_iter().map(|(label, _)| label).collect()
    };
    let folder = |f| ExplorerKey::Folder(Owner::Project, f);
    assert_eq!(words(folder(Folder::Systems)), ["新しいシステム"]);
    assert_eq!(
        words(ExplorerKey::System(system)),
        ["コンポーネントを追加", "削除"]
    );
    // A threat needs an asset first, and problems are found, not added.
    assert_eq!(words(folder(Folder::Threats)), [""; 0]);
    assert_eq!(words(folder(Folder::Problems)), [""; 0]);
}
