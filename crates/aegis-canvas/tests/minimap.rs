//! The minimap (UI-19).

use aegis_canvas::{LayoutConfig, Minimap, NodeStyle, Point, Scene, Size, Viewport};
use aegis_model::{AttackTree, GateKind, Node, NodeId};

fn tall_scene() -> Scene {
    let mut tree =
        AttackTree::new(NodeId::new_v7(), Node::gate(GateKind::Or, "root")).expect("tree");
    for i in 0..20 {
        tree.add_child(
            tree.root(),
            NodeId::new_v7(),
            Node::step(format!("step {i}")),
        )
        .expect("child");
    }
    Scene::from_tree(&tree, LayoutConfig::default(), |_| NodeStyle::default())
}

#[test]
fn it_is_hidden_while_the_whole_tree_is_visible() {
    let scene = tall_scene();
    let mut main = Viewport::new(Size::new(400.0, 300.0));
    assert!(Minimap::new(&scene, &main, Size::new(160.0, 120.0)).is_some());
    main.fit(scene.bounds(), 8.0);
    assert!(Minimap::new(&scene, &main, Size::new(160.0, 120.0)).is_none());
}

#[test]
fn every_node_fits_inside_and_a_click_centres_the_view_there() {
    let scene = tall_scene();
    let mut main = Viewport::new(Size::new(400.0, 300.0));
    let size = Size::new(160.0, 120.0);
    let map = Minimap::new(&scene, &main, size).expect("minimap");
    let list = map.render(&scene, &main);
    assert_eq!(list.items.len(), 22, "21 nodes and the frame");
    for item in &list.items[..21] {
        let aegis_canvas::Item::Rect { rect, .. } = item else {
            panic!("only boxes");
        };
        assert!(rect.origin.x >= 0.0 && rect.origin.y >= 0.0);
        assert!(rect.right() <= size.w && rect.bottom() <= size.h);
    }
    let aegis_canvas::Item::Rect { rect, .. } = &list.items[20] else {
        panic!("a node box");
    };
    let target = rect.center();
    let zoom = main.zoom;
    map.pan(&mut main, target);
    let moved = map.render(&scene, &main);
    let aegis_canvas::Item::Rect { rect: frame, .. } = &moved.items[21] else {
        panic!("the frame");
    };
    let Point { x, y } = frame.center();
    assert!((x - target.x).abs() < 0.01 && (y - target.y).abs() < 0.01);
    assert!((main.zoom - zoom).abs() < f32::EPSILON);
}
