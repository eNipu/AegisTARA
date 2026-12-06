//! Item definition texts (job 195): mention links follow renames and
//! removals, `@` lookup, toolbar text changes, and no panic on any input.

use std::sync::Arc;

use aegis_client::item_text::{
    Format, TextChange, display_markdown, format_change, mention_candidates, mention_href,
    mention_markdown, mention_query, mentions_as_text, parse_mention,
};
use aegis_client::sample::sample_ops;
use aegis_client::view::Selection;
use aegis_client::workspace::{Origin, Workspace};
use aegis_model::{
    AssetId, AssumptionId, ClaimId, ComponentId, ConditionId, ControlId, DamageId, DataFlowId,
    GoalId, InterfaceId, Methodology, NodeId, Op, PartyId, Provenance, SharedStepId, ThreatId,
    TreeId, TrustBoundaryId,
};
use proptest::prelude::*;

const UUID: &str = "019391a2-7c4e-7d2a-9f10-3b5c7e9a1d20";

fn sample() -> Workspace {
    let m = Arc::new(Methodology::iso21434_r155().expect("builtin"));
    let mut ws = Workspace::empty(Arc::clone(&m));
    ws.apply(sample_ops(&m, "demo", 1).expect("sample"), Origin::Edit)
        .expect("sample applies");
    ws
}

fn add_component(ws: &mut Workspace, name: &str) -> ComponentId {
    let id = ComponentId::new_v7();
    let op = Op::AddComponent {
        id,
        name: name.into(),
        parent: None,
        provenance: Provenance::human("demo", 2),
    };
    ws.apply(vec![op], Origin::Edit).expect("component added");
    id
}

fn vid(ws: &Workspace, id: ComponentId) -> String {
    let p = ws.project();
    p.component_idx(&id)
        .and_then(|i| p.component_visual_id(i))
        .expect("visual id")
}

fn apply(text: &str, c: &TextChange) -> String {
    let mut out = text.to_owned();
    out.replace_range(c.range.clone(), &c.text);
    out
}

#[test]
fn href_round_trips_for_every_kind() {
    let all = [
        Selection::Component(ComponentId::new_v7()),
        Selection::Interface(InterfaceId::new_v7()),
        Selection::DataFlow(DataFlowId::new_v7()),
        Selection::TrustBoundary(TrustBoundaryId::new_v7()),
        Selection::Asset(AssetId::new_v7()),
        Selection::Damage(DamageId::new_v7()),
        Selection::Threat(ThreatId::new_v7()),
        Selection::Tree(TreeId::new_v7()),
        Selection::SharedStep(SharedStepId::new_v7()),
        Selection::Control(ControlId::new_v7()),
        Selection::Goal(GoalId::new_v7()),
        Selection::Claim(ClaimId::new_v7()),
        Selection::Party(PartyId::new_v7()),
        Selection::Condition(ConditionId::new_v7()),
        Selection::Assumption(AssumptionId::new_v7()),
    ];
    for s in all {
        let href = mention_href(s).expect("href");
        assert_eq!(parse_mention(&href), Some(s), "{href}");
    }
    let id = AssetId::new_v7();
    assert_eq!(
        mention_href(Selection::Asset(id)),
        Some(format!("aegis:asset/{id}"))
    );
    let tn = Selection::TreeNode(TreeId::new_v7(), NodeId::new_v7());
    assert_eq!(mention_href(tn), None);
    assert_eq!(parse_mention("https://x"), None);
    assert_eq!(parse_mention(&format!("aegis:nothing/{UUID}")), None);
    assert_eq!(parse_mention("aegis:asset/not-a-uuid"), None);
    assert!(parse_mention(&format!("aegis:asset/{UUID}")).is_some());
}

#[test]
fn display_follows_renames_and_marks_removed() {
    let mut ws = sample();
    let id = add_component(&mut ws, "Gateway");
    let v = vid(&ws, id);
    let sel = Selection::Component(id);
    let link = mention_markdown(ws.project(), sel).expect("markdown");
    let href = format!("aegis:component/{id}");
    assert_eq!(link, format!("[{v} Gateway]({href})"));
    let text = format!("See @x and {link} now.");
    let rename = Op::RenameComponent {
        id,
        name: "Gate [A]".into(),
        provenance: Provenance::human("demo", 3),
    };
    ws.apply(vec![rename], Origin::Edit).expect("renamed");
    assert_eq!(
        display_markdown(ws.project(), &text, "removed"),
        format!("See @x and [{v} Gate \\[A\\]]({href}) now.")
    );
    assert_eq!(
        mentions_as_text(ws.project(), &text),
        format!("See @x and {v} Gate [A] now.")
    );
    ws.apply(vec![Op::RemoveComponent { id }], Origin::Edit)
        .expect("removed");
    assert_eq!(
        display_markdown(ws.project(), &text, "removed"),
        format!("See @x and [{v} Gateway (removed)]({href}) now.")
    );
    assert_eq!(
        mentions_as_text(ws.project(), &text),
        format!("See @x and {v} Gateway now.")
    );
}

#[test]
fn plain_links_and_broken_mentions_stay() {
    let ws = sample();
    let t = "[site](https://a.b) [x](aegis:asset/bad) ](aegis: [y]";
    assert_eq!(display_markdown(ws.project(), t, "removed"), t);
    assert_eq!(mentions_as_text(ws.project(), t), t);
    // A broken mention before a real one on the same line stays as it is.
    let t = format!("[a](aegis:nope) [b \\]](aegis:asset/{UUID})");
    assert_eq!(
        display_markdown(ws.project(), &t, "gone"),
        format!("[a](aegis:nope) [b \\] (gone)](aegis:asset/{UUID})")
    );
    assert_eq!(mentions_as_text(ws.project(), &t), "[a](aegis:nope) b ]");
    // A mention whose `)` is on the next line is not a mention.
    let t = format!("[a](aegis:asset/{UUID}\n)");
    assert_eq!(mentions_as_text(ws.project(), &t), t);
}

#[test]
fn mention_query_cases() {
    assert_eq!(mention_query("@br", 3), Some((0..3, "br")));
    assert_eq!(mention_query("a @C0", 5), Some((2..5, "C0")));
    assert_eq!(mention_query("x @", 3), Some((2..3, "")));
    assert_eq!(mention_query("mail@x", 6), None);
    assert_eq!(mention_query("@ x", 3), None);
    let t = "(@ブレーキ";
    assert_eq!(mention_query(t, t.len()), Some((1..t.len(), "ブレーキ")));
    assert_eq!(mention_query(t, t.len() - 1), None);
    assert_eq!(mention_query(t, t.len() + 1), None);
    let long = format!("@{}", "a".repeat(41));
    assert_eq!(mention_query(&long, long.len()), None);
    assert_eq!(
        mention_query(&long, long.len() - 1).map(|q| q.0),
        Some(0..41)
    );
}

#[test]
fn candidates_rank_id_prefix_before_name() {
    let mut ws = sample();
    let a = add_component(&mut ws, "Telematics unit");
    let va = vid(&ws, a);
    let b = add_component(&mut ws, &format!("Spare for {}", va.to_lowercase()));
    let vb = vid(&ws, b);
    let got = mention_candidates(&ws, &va, 10);
    let labels: Vec<_> = got.iter().map(|m| m.label.as_str()).collect();
    assert_eq!(
        labels,
        [
            format!("{va} Telematics unit"),
            format!("{vb} Spare for {}", va.to_lowercase())
        ]
    );
    assert_eq!(got[0].target, Selection::Component(a));
    assert_eq!(
        got[0].markdown,
        format!("[{va} Telematics unit](aegis:component/{a})")
    );
    let cut = mention_candidates(&ws, &va.to_lowercase(), 1);
    assert_eq!(cut.len(), 1);
    assert_eq!(cut[0].target, Selection::Component(a));
    assert_eq!(mention_candidates(&ws, "", 3).len(), 3);
    assert!(mention_candidates(&ws, "zzz-no-such", 5).is_empty());
}

#[test]
fn format_examples() {
    let c = format_change("a brake", 2..7, Format::Bold);
    assert_eq!(apply("a brake", &c), "a **brake**");
    assert_eq!(c.select, 4..9);
    let back = format_change("a **brake**", 4..9, Format::Bold);
    assert_eq!(apply("a **brake**", &back), "a brake");
    assert_eq!(back.select, 2..7);

    let c = format_change("ab", 1..1, Format::Italic);
    assert_eq!((apply("ab", &c), c.select), ("a__b".to_owned(), 2..2));
    let c = format_change("ab", 1..1, Format::Bold);
    assert_eq!((apply("ab", &c), c.select), ("a****b".to_owned(), 3..3));

    let t = "x\none\ntwo\ny";
    let c = format_change(t, 3..7, Format::Heading);
    assert_eq!(apply(t, &c), "x\n## one\n## two\ny");
    assert_eq!(c.select, 2..15);

    let t = "one\n\ntwo";
    let c = format_change(t, 0..t.len(), Format::BulletList);
    assert_eq!(apply(t, &c), "- one\n\n- two");
    let c = format_change(t, 0..t.len(), Format::NumberedList);
    assert_eq!(apply(t, &c), "1. one\n\n2. two");
    let c = format_change("1. one\n\n2. two", 0..3, Format::NumberedList);
    assert_eq!(apply("1. one\n\n2. two", &c), "one\n\n2. two");

    let c = format_change("see brake", 4..9, Format::Link { label: "link" });
    assert_eq!(apply("see brake", &c), "see [brake](https://)");
    assert_eq!(c.select, 12..20);
    let c = format_change("x ", 2..2, Format::Link { label: "link" });
    assert_eq!(apply("x ", &c), "x [link](https://)");
    assert_eq!(&apply("x ", &c)[c.select], "https://");

    let c = format_change("x", 1..1, Format::Table { header: "H" });
    let new = apply("x", &c);
    assert_eq!(new, "x\n\n| H | H |\n| --- | --- |\n|  |  |\n");
    assert_eq!(&new[c.select], "H");
    let c = format_change("", 0..0, Format::Table { header: "Name" });
    assert_eq!(c.text, "| Name | Name |\n| --- | --- |\n|  |  |\n");

    let c = format_change("run cmd", 4..7, Format::InlineCode);
    assert_eq!(apply("run cmd", &c), "run `cmd`");
    let back = format_change("run `cmd`", c.select, Format::InlineCode);
    assert_eq!(apply("run `cmd`", &back), "run cmd");

    let c = format_change("one\ntwo", 0..7, Format::TaskList);
    assert_eq!(apply("one\ntwo", &c), "- [ ] one\n- [ ] two");
    let back = format_change("- [ ] one\n- [x] two", 0..19, Format::TaskList);
    assert_eq!(apply("- [ ] one\n- [x] two", &back), "one\ntwo");
}

#[test]
fn smart_enter_and_indent_lists() {
    use aegis_client::item_text::{indent_line_change, smart_enter_change};

    let c = smart_enter_change("- item", 6).expect("bullet continues");
    assert_eq!(apply("- item", &c), "- item\n- ");

    let c = smart_enter_change("- ", 2).expect("empty bullet exits");
    assert_eq!(apply("- ", &c), "");
    assert_eq!(c.select, 0..0);

    let c = smart_enter_change("  2. second", 11).expect("numbered increments");
    assert_eq!(apply("  2. second", &c), "  2. second\n  3. ");

    let c = smart_enter_change("- [x] done", 10).expect("task continues unchecked");
    assert_eq!(apply("- [x] done", &c), "- [x] done\n- [ ] ");

    assert!(smart_enter_change("plain text", 10).is_none());

    let c = indent_line_change("- item", 4..4, false).expect("indent list");
    assert_eq!(apply("- item", &c), "  - item");
    assert_eq!(c.select, 6..6);

    let c = indent_line_change("  - item", 6..6, true).expect("outdent list");
    assert_eq!(apply("  - item", &c), "- item");
    assert_eq!(c.select, 4..4);

    assert!(indent_line_change("plain", 2..2, false).is_none());
}

fn tricky() -> impl Strategy<Value = String> {
    let parts = prop::sample::select(vec![
        "[",
        "]",
        "(",
        ")",
        "\\",
        "aegis:asset/",
        UUID,
        "é",
        "日",
        "\n",
        " ",
        "a",
        "](aegis:",
    ]);
    prop::collection::vec(parts, 0..30).prop_map(|v| v.concat())
}

fn formats() -> impl Strategy<Value = Format<'static>> {
    prop::sample::select(vec![
        Format::Bold,
        Format::Italic,
        Format::Heading,
        Format::BulletList,
        Format::NumberedList,
        Format::Link { label: "l" },
        Format::Table { header: "日" },
    ])
}

fn check_scan(ws: &Workspace, t: &str) {
    let d = display_markdown(ws.project(), t, "removed");
    let p = mentions_as_text(ws.project(), t);
    if !t.contains("](aegis:") {
        assert_eq!(d, t);
        assert_eq!(p, t);
    }
}

proptest! {
    #[test]
    fn scanning_never_panics(t in ".*", u in tricky()) {
        let ws = sample();
        check_scan(&ws, &t);
        check_scan(&ws, &u);
    }

    #[test]
    fn changes_stay_in_bounds(t in "[a-zé日 \n]{0,40}", a in 0usize..60, b in 0usize..60, f in formats()) {
        let c = format_change(&t, a..b, f);
        prop_assert!(c.range.start <= c.range.end && c.range.end <= t.len());
        prop_assert!(t.is_char_boundary(c.range.start) && t.is_char_boundary(c.range.end));
        let new = apply(&t, &c);
        prop_assert!(c.select.start <= c.select.end && c.select.end <= new.len());
        prop_assert!(new.is_char_boundary(c.select.start) && new.is_char_boundary(c.select.end));
    }

    #[test]
    fn toggles_undo_themselves(t in "[a-zé日 \n]{0,40}", a in 0usize..60, b in 0usize..60, i in 0usize..5) {
        let f = [Format::Bold, Format::Italic, Format::Heading, Format::BulletList, Format::NumberedList][i];
        let c = format_change(&t, a..b, f);
        let new = apply(&t, &c);
        let back = format_change(&new, c.select.clone(), f);
        prop_assert_eq!(apply(&new, &back), t);
    }
}
