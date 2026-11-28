//! The minimap (UI-19): the whole scene small, a frame around what the main
//! view shows, and the pan that a click or drag on it means.

use crate::display::{DisplayList, Item};
use crate::geometry::{Point, Rect, Size};
use crate::scene::Scene;
use crate::style::{Paint, Stroke};
use crate::viewport::{MIN_ZOOM, Viewport};

/// Space between the drawing and the minimap's edge, in screen pixels.
const MARGIN: f32 = 4.0;

/// The whole of a scene inside a small area.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Minimap {
    view: Viewport,
}

impl Minimap {
    /// A minimap of `size` for `scene` seen through `main`; `None` while the
    /// whole tree is visible there, when a minimap has nothing to add.
    /// Time O(1).
    #[must_use]
    pub fn new(scene: &Scene, main: &Viewport, size: Size) -> Option<Self> {
        let (world, seen) = (scene.bounds(), main.world_rect());
        if seen.contains(world.origin) && seen.contains(Point::new(world.right(), world.bottom())) {
            return None;
        }
        let mut view = Viewport::new(size);
        view.fit(world, MARGIN);
        Some(Self { view })
    }

    /// One filled box per node in its rating color, then the frame around
    /// what `main` shows. Positions are those of the main drawing, scaled.
    /// Time O(n).
    #[must_use]
    pub fn render(&self, scene: &Scene, main: &Viewport) -> DisplayList {
        let to_map = |r: Rect| {
            let at = self.view.to_screen(r.origin);
            let z = self.view.zoom.max(MIN_ZOOM);
            Rect::new(at.x, at.y, r.size.w * z, r.size.h * z)
        };
        let mut items: Vec<Item> = scene
            .nodes_in(&scene.bounds())
            .into_iter()
            .filter_map(|v| {
                let world = scene.node_rect(scene.node_idx(v)?)?;
                Some(Item::Rect {
                    rect: to_map(world),
                    fill: Some(Paint::Tone(scene.style(v)?.tone)),
                    stroke: None,
                    radius: 0.0,
                    node: Some(v),
                })
            })
            .collect();
        items.push(Item::Rect {
            rect: to_map(main.world_rect()),
            fill: None,
            stroke: Some(Stroke::solid(Paint::Accent, 1.5)),
            radius: 0.0,
            node: None,
        });
        DisplayList { items }
    }

    /// Centres `main` on the place at `at` in the minimap (a click, or each
    /// step of a drag). The zoom does not change.
    pub fn pan(&self, main: &mut Viewport, at: Point) {
        let world = self.view.to_world(at);
        main.origin = Point::new(
            world.x - main.size.w / main.zoom / 2.0,
            world.y - main.size.h / main.zoom / 2.0,
        );
    }
}
