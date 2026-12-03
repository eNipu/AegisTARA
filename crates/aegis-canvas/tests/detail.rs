//! Card content, geometry, and SVG output at the three detail levels.

use aegis_canvas::{
    DetailLevel, DetailMode, DisplayList, Item, LayoutConfig, NodeDetail, NodeStyle, Point, Rect,
    RenderOptions, Scene, Size, SvgOptions, Tone, Viewport, detail_layout, render_detail, to_svg,
};
use aegis_model::{AttackTree, GateKind, Node, NodeId};

const LEVELS: [DetailLevel; 3] = [
    DetailLevel::Compact,
    DetailLevel::Factors,
    DetailLevel::Full,
];

fn fixture() -> Scene {
    let mut tree =
        AttackTree::new(NodeId::new_v7(), Node::gate(GateKind::Or, "Steal vehicle")).expect("root");
    let root = tree.root();
    let step = tree
        .add_child(root, NodeId::new_v7(), Node::step("Relay key fob"))
        .expect("step");
    let mut scene = Scene::from_tree(&tree, detail_layout(3), |idx| {
        let (score, tone) = if idx == root {
            ("High", Tone::High)
        } else {
            ("13 · Medium", Tone::Medium)
        };
        NodeStyle {
            score: Some(score.into()),
            tone,
            ..NodeStyle::default()
        }
    });
    scene.set_node_detail(
        root,
        NodeDetail {
            risks: Some(["Initial risk: High".into(), "Residual risk: Medium".into()]),
            ..NodeDetail::default()
        },
    );
    scene.set_node_detail(
        step,
        NodeDetail {
            factors: [
                "Expertise: Proficient",
                "Equipment: Standard",
                "Time: One day",
            ]
            .map(String::from)
            .to_vec(),
            feasibility: Some([
                "Initial feasibility: High".into(),
                "Residual feasibility: Medium".into(),
            ]),
            ..NodeDetail::default()
        },
    );
    scene
}

fn labels(list: &DisplayList) -> Vec<&str> {
    list.items
        .iter()
        .filter_map(|item| match item {
            Item::Text { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect()
}

fn assert_content(list: &DisplayList, level: DetailLevel) {
    let labels = labels(list);
    for label in [
        "Steal vehicle",
        "Relay key fob",
        "OR",
        "step",
        "13 · Medium",
    ] {
        assert!(labels.contains(&label), "{label} at {level:?}");
    }
    for label in [
        "Expertise: Proficient",
        "Equipment: Standard",
        "Time: One day",
    ] {
        assert_eq!(
            labels.contains(&label),
            level != DetailLevel::Compact,
            "{label}"
        );
    }
    for label in [
        "Initial risk: High",
        "Residual risk: Medium",
        "Initial feasibility: High",
        "Residual feasibility: Medium",
    ] {
        assert_eq!(
            labels.contains(&label),
            level == DetailLevel::Full,
            "{label}"
        );
    }
}

#[test]
fn automatic_boundaries_and_pins() {
    let scene = fixture();
    let mut view = Viewport::new(Size::new(1200.0, 400.0));
    let options = RenderOptions::default();
    let auto = DetailMode::default();
    assert_eq!(auto, DetailMode::Auto);
    for (zoom, level) in [
        (0.8_f32.next_down(), DetailLevel::Compact),
        (0.8, DetailLevel::Factors),
        (1.2_f32.next_down(), DetailLevel::Factors),
        (1.2, DetailLevel::Full),
    ] {
        view.zoom = zoom;
        assert_eq!(auto.resolve(zoom), level);
        assert_content(&render_detail(&scene, &view, &options, auto), level);
    }
    view.zoom = 0.1;
    assert!(labels(&render_detail(&scene, &view, &options, auto)).is_empty());
    for level in LEVELS {
        let mode = DetailMode::Pinned(level);
        assert_eq!(mode.resolve(view.zoom), level);
        assert_eq!(mode.resolve(2.0), level);
        assert_content(&render_detail(&scene, &view, &options, mode), level);
    }
}

#[test]
fn full_card_fits_sixteen_long_factors_and_both_pairs() {
    let config = detail_layout(16);
    assert_eq!(config.node, Size::new(420.0, 272.0));
    assert_eq!(detail_layout(15), config);
    let legacy = LayoutConfig::default();
    assert_eq!((config.gap_x, config.gap_y), (legacy.gap_x, legacy.gap_y));
    assert_eq!(legacy.node, Size::new(210.0, 60.0));
    let title = format!("Title {}", "long ".repeat(100));
    let mut tree =
        AttackTree::new(NodeId::new_v7(), Node::gate(GateKind::Or, title)).expect("root");
    let root = tree.root();
    let mut scene = Scene::from_tree(&tree, config, |_| NodeStyle::default());
    let outside = tree
        .add_child(root, NodeId::new_v7(), Node::step("Outside the scene"))
        .expect("step");
    let rect = scene.node_rect(root).expect("root rectangle");
    let long = |prefix| format!("{prefix} {}", "long ".repeat(100));
    let detail = NodeDetail {
        factors: (0..16).map(|i| long(format!("Factor {i:02}"))).collect(),
        feasibility: Some([
            long("Initial feasibility".into()),
            long("Residual feasibility".into()),
        ]),
        risks: Some([long("Initial risk".into()), long("Residual risk".into())]),
    };
    assert_eq!(scene.node_detail(0), None);
    scene.set_node_detail(outside, detail.clone());
    assert_eq!(scene.node_detail(1), None);
    scene.set_node_detail(root, detail);
    assert_eq!(scene.node_rect(root), Some(rect));
    assert_eq!(scene.hit_test(rect.center()), Some(root));
    let view = Viewport::new(config.node);
    let list = render_detail(
        &scene,
        &view,
        &RenderOptions::default(),
        DetailMode::Pinned(DetailLevel::Full),
    );
    let rows: Vec<_> = list
        .items
        .iter()
        .filter_map(|item| match item {
            Item::Text { at, text, size, .. } => Some((at, text, size)),
            _ => None,
        })
        .collect();
    assert_eq!(rows.len(), 23);
    assert!(rows[1].1.ends_with('…'));
    for (i, (at, text, size)) in rows[2..18].iter().enumerate() {
        assert!(text.starts_with(&format!("Factor {i:02}")));
        assert!(text.ends_with('…'));
        let cell_right = if i % 2 == 0 { 213.0 } else { 410.0 };
        assert!(at.x + text.chars().count() as f32 * **size * 0.55 < cell_right);
        assert_eq!(at.y, 46.0 + (i / 2) as f32 * 18.0);
    }
    for (i, prefix) in [
        "Initial feasibility",
        "Residual feasibility",
        "Initial risk",
        "Residual risk",
    ]
    .into_iter()
    .enumerate()
    {
        assert!(rows[18 + i].1.starts_with(prefix));
        assert!(rows[18 + i].1.ends_with('…'));
    }
    assert!(rows[21].0.y < rows[22].0.y - *rows[22].2);
}

#[test]
fn pinned_svg_cards_preserve_projected_geometry_and_hit_targets() {
    let scene = fixture();
    let view = Viewport {
        origin: Point::new(-16.0, -16.0),
        zoom: 0.75,
        size: Size::new(696.0, 147.0),
    };
    let project = |p: Point| {
        Point::new(
            (p.x - view.origin.x) * view.zoom,
            (p.y - view.origin.y) * view.zoom,
        )
    };
    for level in LEVELS {
        let list = render_detail(
            &scene,
            &view,
            &RenderOptions::default(),
            DetailMode::Pinned(level),
        );
        assert_content(&list, level);
        let rects: Vec<_> = list
            .items
            .iter()
            .filter_map(|item| match item {
                Item::Rect {
                    rect,
                    node: Some(v),
                    ..
                } => Some((*v, *rect)),
                _ => None,
            })
            .collect();
        assert_eq!(rects.len(), scene.len());
        for (i, (v, actual)) in rects.into_iter().enumerate() {
            assert_eq!(v as usize, i);
            let world = scene
                .node_rect(scene.node_idx(v).expect("node"))
                .expect("rectangle");
            let origin = project(world.origin);
            assert_eq!(
                actual,
                Rect::new(
                    origin.x,
                    origin.y,
                    world.size.w * view.zoom,
                    world.size.h * view.zoom
                )
            );
            assert_eq!(list.node_at(project(world.center())), Some(v));
        }
        let endpoints: Vec<_> = list
            .items
            .iter()
            .filter_map(|item| match item {
                Item::Curve { from, to, .. } => Some((*from, *to)),
                _ => None,
            })
            .collect();
        let expected: Vec<_> = scene
            .edges()
            .iter()
            .map(|&edge| {
                let (from, to) = scene.edge_ends(edge);
                (project(from), project(to))
            })
            .collect();
        assert_eq!(endpoints, expected);
        let svg = to_svg(&list, view.size, &SvgOptions::light());
        match level {
            DetailLevel::Compact => insta::assert_snapshot!("compact", svg),
            DetailLevel::Factors => insta::assert_snapshot!("factors", svg),
            DetailLevel::Full => insta::assert_snapshot!("full", svg),
        }
    }
}
