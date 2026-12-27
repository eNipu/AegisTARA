//! Attack tree canvas tab (`187-tree-tab`, `Tree3.dc.html`).
//!
//! Renders an `aegis_canvas::Scene` + `DisplayList` inside GPUI: cubic Bézier
//! edges are painted via `gpui::canvas` (`PathBuilder::cubic_bezier_to`) and
//! laid-out node boxes are positioned interactively from the same display list.
//! Every edit goes through `Workbench::apply_edit` so read-only guards, undo,
//! and live evaluation stay in `aegis-client`.

use aegis_canvas::{
    DetailLevel, DetailMode, Direction, DisplayList, Item, LayoutConfig, Minimap, NodeKind,
    NodeStyle, Paint, Point, RenderOptions, Scene, Size, Tone, Viewport, render_detail,
};
use aegis_client::base::BaseMark;
use aegis_client::canvas_words::{CanvasWords, node_sentence};
use aegis_client::commands::Edit;
use aegis_client::i18n::Catalog;
use aegis_client::library::{InsertMode, InsertOptions, LibraryView};
use aegis_client::table::Tone as ClientTone;
use aegis_client::view::{Selection, SuggestionRow, detailed_tree_scene_with_ghosts};
use aegis_client::workspace::Workspace;
use aegis_model::library::LibraryPack;
use aegis_model::{GateKind, GhostTreeNode, NodeId, NodeIdx, SuggestionId, TreeId};
use std::time::Instant;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    App, AppContext as _, Bounds, Context, Entity, FocusHandle, Hsla, InteractiveElement as _,
    IntoElement, MouseButton, ParentElement as _, PathBuilder, Pixels, Render, Role, SharedString,
    StatefulInteractiveElement as _, Styled as _, Subscription, WeakEntity, Window, canvas, div,
    point, px,
};
use gpui_component::input::{Input, InputEvent, InputState};
use gpui_component::tooltip::Tooltip;
use gpui_component::{ActiveTheme as _, StyledExt as _, h_flex};
use std::cell::Cell;
use std::collections::HashMap;
use std::rc::Rc;

use super::color;
use super::find_bar::{FindBar, FindEvent};
use super::panels::dock_panel;
use super::tree_edit::{NodeMenu, Rename};
use super::widgets::{
    HoldsKeyboard as _, Pressable as _, ZOOM_ANIM_MS, bar_sep, breadcrumb_bar, ease_out_quint,
    said, speaking, styled_chip, tone_pill_colors,
};
use super::workbench::Workbench;
use crate::theme::{Tokens, dark, light};

mod company_library;

/// Default canvas viewport dimensions before the first layout measurement.
const DEFAULT_VIEW_W: f32 = 960.0;
const DEFAULT_VIEW_H: f32 = 520.0;

/// The minimap's size and its distance from the canvas corner.
const MINIMAP: Size = Size::new(180.0, 120.0);
const MINIMAP_INSET: f32 = 8.0;

/// Interactive attack tree canvas view.
pub struct TreeTab {
    pub(super) focus_handle: FocusHandle,
    tree_id: TreeId,
    title: SharedString,
    breadcrumb: Vec<SharedString>,
    system_slot: Option<u8>,
    pub(super) scene: Scene,
    node_ids: Vec<NodeId>,
    ghosts: HashMap<usize, GhostTreeNode>,
    pub(super) focused_ghost: Option<SuggestionId>,
    fit_new_ghosts: bool,
    /// The zoom and origin of the last fit. While they are unchanged, the
    /// tree is fitted again when the canvas changes its size.
    fitted: Option<(f32, Point)>,
    base_marks: HashMap<NodeId, BaseMark>,
    pub(super) selected: Option<NodeId>,
    viewport: Viewport,
    detail_mode: DetailMode,
    pub(super) read_only: bool,
    pub(super) library: Option<LibraryView>,
    pub(super) suggestion_branch: Option<SuggestionId>,
    pub(super) suggestion_rows: Vec<SuggestionRow>,
    library_search: Option<(Entity<InputState>, Subscription)>,
    find: Option<(Entity<FindBar>, Subscription)>,
    library_ratings: bool,
    company: company_library::CompanyDrawer,
    pub(super) rename: Option<Rename>,
    pub(super) menu: Option<NodeMenu>,
    pub(super) drag: Option<gpui::Point<Pixels>>,
    /// Eased zoom animation in flight: the painted viewport lerps from
    /// `from` to the logical `viewport` values. `None` paints `viewport`.
    zoom_anim: Option<ZoomAnim>,
    /// Where the minimap was last drawn, to read clicks on it.
    minimap_origin: Rc<Cell<gpui::Point<Pixels>>>,
    pub(super) catalog: Rc<Catalog>,
    pub(super) workbench: WeakEntity<Workbench>,
    light: Tokens,
    dark: Tokens,
}

/// An in-flight eased zoom: painted values lerp from `from` toward the
/// logical viewport over [`ZOOM_ANIM_MS`](super::widgets::ZOOM_ANIM_MS).
struct ZoomAnim {
    from_zoom: f32,
    from_origin: Point,
    start: Instant,
}

impl TreeTab {
    /// Builds a tree canvas tab for `tree_id` from `ws`.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        tree_id: TreeId,
        breadcrumb: Vec<SharedString>,
        system_slot: Option<u8>,
        selected_node: Option<NodeId>,
        ws: &Workspace,
        marks: &HashMap<Selection, BaseMark>,
        read_only: bool,
        workbench: WeakEntity<Workbench>,
        catalog: Rc<Catalog>,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut tab = Self {
            focus_handle: cx.focus_handle().tab_stop(true),
            tree_id,
            title: SharedString::from(catalog.tr("tree-caption")),
            breadcrumb,
            system_slot,
            scene: Scene::from_tree(
                &aegis_model::AttackTree::new(NodeId::new_v7(), aegis_model::Node::step("Empty"))
                    .expect("empty fallback tree"),
                LayoutConfig::default(),
                |_| NodeStyle::default(),
            ),
            node_ids: Vec::new(),
            ghosts: HashMap::new(),
            focused_ghost: None,
            fit_new_ghosts: false,
            fitted: None,
            base_marks: HashMap::new(),
            selected: selected_node,
            viewport: Viewport::new(Size::new(DEFAULT_VIEW_W, DEFAULT_VIEW_H)),
            detail_mode: DetailMode::Auto,
            read_only,
            library: None,
            suggestion_branch: None,
            suggestion_rows: Vec::new(),
            library_search: None,
            find: None,
            library_ratings: false,
            company: company_library::CompanyDrawer::default(),
            rename: None,
            menu: None,
            drag: None,
            zoom_anim: None,
            minimap_origin: Rc::default(),
            catalog,
            workbench,
            light: light(),
            dark: dark(),
        };
        tab.rebuild(ws, marks);
        tab.fit_to_view();
        tab
    }

    /// Rebuilds the laid-out `aegis_canvas::Scene` after a workspace change.
    pub fn refresh(
        &mut self,
        breadcrumb: Vec<SharedString>,
        system_slot: Option<u8>,
        ws: &Workspace,
        marks: &HashMap<Selection, BaseMark>,
        read_only: bool,
        cx: &mut Context<Self>,
    ) {
        self.breadcrumb = breadcrumb;
        self.system_slot = system_slot;
        self.read_only = read_only;
        self.rebuild(ws, marks);
        let gone = |n: NodeId| read_only || !self.node_ids.contains(&n);
        if self.menu.as_ref().is_some_and(|m| gone(m.node)) {
            self.menu = None;
        }
        if self.rename.as_ref().is_some_and(|r| gone(r.node)) {
            self.rename = None;
            // The workbench is updating this tab, so tell it afterwards.
            let me = cx.entity();
            cx.defer(move |cx| me.update(cx, |t, cx| t.notify_dirty(cx)));
        }
        cx.notify();
    }

    /// The scene position of `node`.
    pub(super) fn position(&self, node: NodeId) -> Option<u32> {
        let at = self.node_ids.iter().position(|n| *n == node)?;
        u32::try_from(at).ok()
    }

    fn node_id_at(&self, position: usize) -> Option<NodeId> {
        self.node_ids
            .get(position)
            .copied()
            .or_else(|| self.ghosts.get(&position).map(|ghost| ghost.node_id))
    }

    fn focused_index(&self) -> Option<NodeIdx> {
        let position = if let Some(id) = self.focused_ghost {
            self.ghosts
                .iter()
                .find_map(|(&pos, ghost)| (ghost.suggestion_id == id).then_some(pos as u32))
        } else {
            self.selected.and_then(|id| self.position(id))
        };
        self.scene.node_idx(position?)
    }

    pub(super) fn can_edit_nodes(&self) -> bool {
        !self.read_only && self.focused_ghost.is_none()
    }

    /// Opens or closes the library drawer.
    pub fn toggle_library(&mut self, cx: &mut Context<Self>) {
        self.company_close();
        self.library = match self.library.take() {
            Some(_) => None,
            None => Some(LibraryView::new(std::sync::Arc::new(
                LibraryPack::builtin_demo(),
            ))),
        };
        cx.notify();
    }

    /// The library drawer's state, when it is open.
    #[must_use]
    pub fn library(&self) -> Option<&LibraryView> {
        self.library.as_ref()
    }

    /// Picks the library row `row` (or none).
    pub fn library_pick(&mut self, row: Option<usize>, cx: &mut Context<Self>) {
        if let Some(l) = &mut self.library {
            l.pick(row);
            cx.notify();
        }
    }

    /// Turns the library facet at `position` on or off.
    pub fn library_toggle_facet(&mut self, position: usize, cx: &mut Context<Self>) {
        if let Some(l) = &mut self.library {
            l.toggle_facet(position);
            cx.notify();
        }
    }

    /// Narrows the library list to `text`.
    pub fn library_search(&mut self, text: &str, cx: &mut Context<Self>) {
        if let Some(l) = &mut self.library {
            l.set_query(text);
            cx.notify();
        }
    }

    /// The drawer's search field, once the drawer is drawn.
    #[must_use]
    pub fn library_search_input(&self) -> Option<&Entity<InputState>> {
        self.library_search.as_ref().map(|(input, _)| input)
    }

    /// Whether inserted steps bring the library's suggested ratings.
    pub fn library_set_ratings(&mut self, on: bool, cx: &mut Context<Self>) {
        self.library_ratings = on;
        cx.notify();
    }

    /// Copies the picked library item under the selected gate, or in place of
    /// the selected step (the root when nothing is selected).
    pub fn insert_library(&mut self, cx: &mut Context<Self>) {
        let Some(l) = &self.library else {
            return;
        };
        let Some(item) = l.picked_item() else {
            return;
        };
        let Some(node) = self.selected.or_else(|| self.node_ids.first().copied()) else {
            return;
        };
        let Some(pos) = self.node_ids.iter().position(|n| *n == node) else {
            return;
        };
        let tree = self.tree_id;
        let mode = match self.scene.kind(pos as u32) {
            NodeKind::Gate(_) => InsertMode::UnderGate { tree, gate: node },
            NodeKind::Step => InsertMode::InPlaceOfLeaf { tree, leaf: node },
        };
        let edit = Edit::InsertLibraryItem {
            pack: l.pack().clone(),
            item,
            mode,
            options: InsertOptions {
                with_ratings: self.library_ratings,
                language: self.catalog.language(),
                ..InsertOptions::default()
            },
        };
        self.run_edit(edit, cx);
    }

    /// Updates the highlighted node in the canvas without triggering a loop.
    pub fn set_selected(&mut self, node: Option<NodeId>, cx: &mut Context<Self>) {
        if node.is_some_and(|id| self.position(id).is_none()) {
            return;
        }
        if self.focused_ghost.take().is_some() || self.selected != node {
            self.selected = node;
            self.company_selection_changed();
            cx.notify();
        }
    }

    /// The tree displayed by this tab.
    #[must_use]
    pub fn tree_id(&self) -> TreeId {
        self.tree_id
    }

    /// The currently selected node, if any.
    #[must_use]
    pub fn selected_node(&self) -> Option<NodeId> {
        self.selected
    }

    /// Number of nodes laid out in the current scene.
    #[must_use]
    pub fn node_count(&self) -> usize {
        self.scene.len()
    }

    /// Current zoom level as a percentage (e.g. `100` for 1:1).
    #[must_use]
    pub fn zoom_percent(&self) -> u32 {
        (self.viewport.zoom * 100.0).round().max(1.0) as u32
    }

    /// Zooms in by 20% around the viewport centre, eased.
    pub fn zoom_in(&mut self, cx: &mut Context<Self>) {
        let c = Point::new(self.viewport.size.w / 2.0, self.viewport.size.h / 2.0);
        self.zoom_at_animated(c, 1.2, cx);
    }

    /// Zooms out by 20% around the viewport centre, eased.
    pub fn zoom_out(&mut self, cx: &mut Context<Self>) {
        let c = Point::new(self.viewport.size.w / 2.0, self.viewport.size.h / 2.0);
        self.zoom_at_animated(c, 1.0 / 1.2, cx);
    }

    /// Resets zoom to 100% and pans the tree origin cleanly into view, eased.
    pub fn zoom_reset(&mut self, cx: &mut Context<Self>) {
        let (fz, fo) = self.painted_zoom_origin();
        self.viewport.zoom = 1.0;
        let b = self.scene.bounds();
        self.viewport.origin = Point::new(b.origin.x - 24.0, b.origin.y - 24.0);
        self.begin_zoom_anim(fz, fo, cx);
        cx.notify();
    }

    /// Zooms directly from a touchpad pinch gesture (`delta` from
    /// `PinchEvent`); the gesture itself supplies the smoothing.
    pub fn zoom_by_pinch(&mut self, delta: f32, cx: &mut Context<Self>) {
        let factor = (1.0 + delta).clamp(0.5, 2.0);
        let c = Point::new(self.viewport.size.w / 2.0, self.viewport.size.h / 2.0);
        self.zoom_anim = None;
        self.viewport.zoom_at(c, factor);
        cx.notify();
    }

    /// Zooms by `factor` around `screen_point`; the logical viewport jumps
    /// immediately while the painted viewport eases over [`ZOOM_ANIM_MS`].
    fn zoom_at_animated(&mut self, screen_point: Point, factor: f32, cx: &mut Context<Self>) {
        let (fz, fo) = self.painted_zoom_origin();
        self.viewport.zoom_at(screen_point, factor);
        self.begin_zoom_anim(fz, fo, cx);
        cx.notify();
    }

    /// The zoom and origin currently painted.
    fn painted_zoom_origin(&self) -> (f32, Point) {
        let vp = self.painted_viewport();
        (vp.zoom, vp.origin)
    }

    /// The viewport as painted: the logical one, or the eased one while a
    /// zoom animation is in flight.
    fn painted_viewport(&self) -> Viewport {
        let mut vp = self.viewport;
        if let Some(a) = &self.zoom_anim {
            let t = a.start.elapsed().as_millis() as f32 / ZOOM_ANIM_MS as f32;
            let e = ease_out_quint(t);
            vp.zoom = a.from_zoom + (self.viewport.zoom - a.from_zoom) * e;
            vp.origin = Point::new(
                a.from_origin.x + (self.viewport.origin.x - a.from_origin.x) * e,
                a.from_origin.y + (self.viewport.origin.y - a.from_origin.y) * e,
            );
        }
        vp
    }

    /// Starts an eased zoom from the painted values to the logical ones;
    /// skipped entirely under reduce-motion.
    fn begin_zoom_anim(&mut self, from_zoom: f32, from_origin: Point, cx: &Context<Self>) {
        if cx.reduce_motion() {
            self.zoom_anim = None;
        } else {
            self.zoom_anim = Some(ZoomAnim {
                from_zoom,
                from_origin,
                start: Instant::now(),
            });
        }
    }

    /// Advances the zoom animation one frame; called from `on_next_frame`.
    fn tick_zoom_anim(&mut self, cx: &mut Context<Self>) {
        if self
            .zoom_anim
            .as_ref()
            .is_some_and(|a| a.start.elapsed().as_millis() >= ZOOM_ANIM_MS)
        {
            self.zoom_anim = None;
        }
        cx.notify();
    }

    /// Dismisses the innermost active overlay on Escape:
    /// rename -> node menu -> fragment save bar -> library drawer -> company drawer.
    fn dismiss_escape(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.is_renaming() {
            self.cancel_rename(window, cx);
            return true;
        }
        if self.menu.take().is_some() {
            cx.notify();
            return true;
        }
        if self.dismiss_fragment_save() {
            cx.notify();
            return true;
        }
        if self.library.take().is_some() {
            cx.notify();
            return true;
        }
        if self.is_company_open() {
            self.company_close();
            cx.notify();
            return true;
        }
        false
    }

    /// Moves the selection one step in `dir` and scrolls it into view.
    pub fn navigate(&mut self, dir: Direction, cx: &mut Context<Self>) {
        let from = self.focused_index().or_else(|| self.scene.root());
        let Some(from) = from else {
            return;
        };
        let Some(to) = self.scene.navigate(from, dir) else {
            return;
        };
        if let Some(rect) = self.scene.node_rect(to) {
            self.viewport.reveal(rect, 24.0);
        }
        if let Some(id) = self.node_id_at(to.index()) {
            self.select_node(id, cx);
        }
    }

    /// Opens the search line, or gives it the keyboard when it is open.
    pub fn open_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((bar, _)) = &self.find {
            let bar = bar.clone();
            bar.update(cx, |bar, cx| bar.focus(window, cx));
            return;
        }
        let catalog = Rc::clone(&self.catalog);
        let bar = cx.new(|cx| FindBar::new(catalog, window, cx));
        let sub = cx.subscribe_in(&bar, window, |this, bar, ev: &FindEvent, window, cx| {
            if *ev == FindEvent::Close {
                this.find = None;
                window.focus(&this.focus_handle, cx);
                cx.notify();
                return;
            }
            let hits = this.found(cx);
            // Enter goes on; while typing the selection stays on a step that
            // still matches.
            let at = this.selected.and_then(|id| this.position(id));
            let from = match ev {
                FindEvent::Next => at.map_or(0, |p| p + 1),
                _ => at.unwrap_or(0),
            };
            let next = hits.iter().find(|&&p| p >= from).or(hits.first());
            if let Some(&p) = next {
                this.show_node(p, cx);
            }
            let all = this.node_ids.len();
            bar.update(cx, |bar, cx| bar.set_hits(hits.len(), all, cx));
        });
        self.find = Some((bar, sub));
        cx.notify();
    }

    /// The open search line, if any.
    #[must_use]
    pub fn find_bar(&self) -> Option<&Entity<FindBar>> {
        self.find.as_ref().map(|(bar, _)| bar)
    }

    /// The positions of the steps whose words match the search line.
    fn found(&self, cx: &App) -> Vec<u32> {
        let bar = self.find_bar().map(|bar| bar.read(cx));
        let Some(find) = bar.and_then(FindBar::find) else {
            return Vec::new();
        };
        let all = u32::try_from(self.scene.len()).unwrap_or(u32::MAX);
        (0..all)
            .filter(|&p| find.hit(&[self.scene.label(p)]))
            .collect()
    }

    /// Selects the step at `position` and scrolls it into view.
    fn show_node(&mut self, position: u32, cx: &mut Context<Self>) {
        self.scroll_to(position);
        if let Some(id) = self.node_id_at(position as usize) {
            self.select_node(id, cx);
        }
    }

    /// Pans by a screen distance.
    pub fn pan(&mut self, dx: f32, dy: f32, cx: &mut Context<Self>) {
        self.zoom_anim = None;
        self.viewport.pan_by_screen(dx, dy);
        cx.notify();
    }

    fn on_key(&mut self, ev: &gpui::KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        // Keys typed in the rename or search field are text, not shortcuts.
        if !self.focus_handle.is_focused(window) {
            return;
        }
        let key = ev.keystroke.key.as_str();
        if self.menu.is_some() {
            self.menu_key(key, window, cx);
            return;
        }
        match key {
            "f2" => {
                if self.begin_rename(window, cx) {
                    cx.stop_propagation();
                }
            }
            "f10" if ev.keystroke.modifiers.shift => {
                if let Some(node) = self.selected {
                    self.open_menu(node, window, cx);
                    cx.stop_propagation();
                }
            }
            "left" => self.navigate(Direction::Left, cx),
            "right" => self.navigate(Direction::Right, cx),
            "up" => self.navigate(Direction::Up, cx),
            "down" => self.navigate(Direction::Down, cx),
            "+" | "=" => self.zoom_in(cx),
            "-" => self.zoom_out(cx),
            "0" => self.zoom_reset(cx),
            "f" => self.fit(cx),
            "delete" | "backspace" if !self.read_only => self.remove_selected_node(cx),
            _ => {}
        }
    }

    /// Fits the whole tree inside the current viewport.
    pub fn fit_to_view(&mut self) {
        if !self.scene.is_empty() {
            self.viewport.fit(self.scene.bounds(), 32.0);
            self.fitted = Some((self.viewport.zoom, self.viewport.origin));
        }
    }

    /// Fits the whole tree inside the current viewport and notifies GPUI.
    pub fn fit(&mut self, cx: &mut Context<Self>) {
        self.fit_to_view();
        cx.notify();
    }

    /// The minimap, while part of the tree is out of view.
    #[must_use]
    pub fn minimap(&self) -> Option<Minimap> {
        Minimap::new(&self.scene, &self.viewport, MINIMAP)
    }

    /// Centres the canvas on the place at `at` in the minimap.
    pub fn minimap_pan(&mut self, at: Point, cx: &mut Context<Self>) {
        if let Some(map) = self.minimap() {
            map.pan(&mut self.viewport, at);
            cx.notify();
        }
    }

    fn minimap_pointer(&mut self, at: gpui::Point<Pixels>, cx: &mut Context<Self>) {
        let origin = self.minimap_origin.get();
        let at = Point::new(f32::from(at.x - origin.x), f32::from(at.y - origin.y));
        self.minimap_pan(at, cx);
    }

    /// Takes the canvas size the layout gave it.
    fn measured(&mut self, size: Size, cx: &mut Context<Self>) {
        let resized = self.viewport.size != size;
        let untouched = self.fitted == Some((self.viewport.zoom, self.viewport.origin));
        self.viewport.size = size;
        let visible = self.viewport.world_rect();
        let need_fit = std::mem::take(&mut self.fit_new_ghosts)
            && self.ghosts.keys().any(|&pos| {
                self.scene
                    .node_idx(pos as u32)
                    .and_then(|idx| self.scene.node_rect(idx))
                    .is_some_and(|rect| {
                        !visible.contains(rect.origin)
                            || !visible.contains(Point::new(rect.right(), rect.bottom()))
                    })
            });
        if need_fit || (resized && untouched) {
            self.fit_to_view();
        }
        if resized || need_fit {
            cx.notify();
        }
    }

    /// Produces the current toolkit-neutral display list from `aegis-canvas`.
    /// This is the logical viewport; the canvas paints
    /// [`Self::painted_display_list`], which eases toward it while a zoom
    /// animation is in flight.
    #[must_use]
    pub fn display_list(&self) -> DisplayList {
        self.render_with(&self.viewport)
    }

    /// The display list as painted: eased toward the logical one during a
    /// zoom animation.
    fn painted_display_list(&self) -> DisplayList {
        self.render_with(&self.painted_viewport())
    }

    fn render_with(&self, viewport: &Viewport) -> DisplayList {
        let words = CanvasWords::new(&self.catalog);
        render_detail(
            &self.scene,
            viewport,
            &RenderOptions {
                selected: self.focused_index(),
                words: words.node_words(),
            },
            self.detail_mode,
        )
    }

    /// Shows `node`, which the workbench has selected, and scrolls to it.
    pub(super) fn follow(&mut self, node: NodeId, cx: &mut Context<Self>) {
        if let Some(position) = self.position(node) {
            self.set_selected(Some(node), cx);
            self.scroll_to(position);
            cx.notify();
        }
    }

    fn scroll_to(&mut self, position: u32) {
        let node = self.scene.node_idx(position);
        if let Some(rect) = node.and_then(|i| self.scene.node_rect(i)) {
            self.viewport.reveal(rect, 24.0);
        }
    }

    /// Focuses a proposal or selects a committed node for the inspector.
    pub fn select_node(&mut self, node_id: NodeId, cx: &mut Context<Self>) {
        if let Some(ghost) = self.ghosts.values().find(|ghost| ghost.node_id == node_id) {
            if self.rename.is_none() {
                self.focused_ghost = Some(ghost.suggestion_id);
                self.company_selection_changed();
                self.menu = None;
                self.library = None;
                cx.notify();
            }
            return;
        }
        if self.position(node_id).is_none() {
            return;
        }
        self.set_selected(Some(node_id), cx);
        let tree_id = self.tree_id;
        let wb = self.workbench.clone();
        let _ = wb.update(cx, |w, cx| {
            w.select_element_skipping(Some(Selection::TreeNode(tree_id, node_id)), None, cx);
        });
        cx.notify();
    }

    /// Applies an edit via the workbench without double-leasing `self`, then
    /// rebuilds the local scene if the edit succeeded.
    pub(super) fn run_edit(&mut self, edit: Edit, cx: &mut Context<Self>) -> bool {
        if self.focused_ghost.is_some() {
            return false;
        }
        let me = cx.entity_id();
        let wb = self.workbench.clone();
        let applied = wb
            .update(cx, |w, cx| w.apply_edit_skipping(&edit, Some(me), cx))
            .unwrap_or(false);
        if applied {
            let _ = wb.read_with(cx, |w, _| {
                self.rebuild(w.workspace(), w.base_marks());
            });
            cx.notify();
        }
        applied
    }

    /// Adds a child step or gate under the selected node (or the root).
    pub fn add_child(&mut self, gate: Option<GateKind>, label: &str, cx: &mut Context<Self>) {
        let Some(parent) = self.selected.or_else(|| self.node_ids.first().copied()) else {
            return;
        };
        let edit = Edit::AddTreeChild {
            tree: self.tree_id,
            parent,
            id: NodeId::new_v7(),
            gate,
            label: label.to_owned(),
        };
        self.run_edit(edit, cx);
    }

    /// Adds a step (`None`) or a gate under the selected node, named "New …".
    pub(super) fn add_new(&mut self, gate: Option<GateKind>, cx: &mut Context<Self>) {
        let name = self.catalog.tr(match gate {
            None => "tree-new-step",
            Some(GateKind::Or) => "tree-new-or",
            Some(GateKind::And | GateKind::SeqAnd) => "tree-new-and",
        });
        self.add_child(gate, &name, cx);
    }

    /// Adds a step named "New attack step" beside the selected node.
    pub(super) fn add_new_sibling(&mut self, cx: &mut Context<Self>) {
        let name = self.catalog.tr("tree-new-step");
        self.add_sibling(&name, cx);
    }

    /// Cycles the gate logic (`OR` -> `AND` -> `SEQ`) on the selected gate node.
    pub fn cycle_selected_gate(&mut self, cx: &mut Context<Self>) {
        let Some(node) = self.selected else {
            return;
        };
        let Some(pos) = self.node_ids.iter().position(|n| *n == node) else {
            return;
        };
        let NodeKind::Gate(kind) = self.scene.kind(pos as u32) else {
            return;
        };
        let next = match kind {
            GateKind::Or => GateKind::And,
            GateKind::And => GateKind::SeqAnd,
            GateKind::SeqAnd => GateKind::Or,
        };
        let edit = Edit::SetTreeNodeGate {
            tree: self.tree_id,
            node,
            gate: next,
        };
        self.run_edit(edit, cx);
    }

    fn selected_non_root(&self) -> Option<NodeId> {
        let node = self.selected?;
        let root = self
            .scene
            .root()
            .and_then(|r| self.node_ids.get(r.index()).copied());
        (Some(node) != root).then_some(node)
    }

    /// Adds a sibling step right after the selected non-root node.
    pub fn add_sibling(&mut self, label: &str, cx: &mut Context<Self>) {
        let Some(node) = self.selected_non_root() else {
            return;
        };
        self.run_edit(
            Edit::AddSiblingNode {
                tree: self.tree_id,
                node,
                id: NodeId::new_v7(),
                gate: None,
                label: label.to_owned(),
            },
            cx,
        );
    }

    /// Moves the selected non-root node up (`-1`) or down (`1`) among its siblings.
    pub fn move_selected(&mut self, delta: isize, cx: &mut Context<Self>) {
        let Some(node) = self.selected_non_root() else {
            return;
        };
        self.run_edit(
            Edit::MoveTreeNode {
                tree: self.tree_id,
                node,
                delta,
            },
            cx,
        );
    }

    /// Removes the selected non-root node via `Edit::RemoveTreeNode`.
    pub fn remove_selected_node(&mut self, cx: &mut Context<Self>) {
        let Some(node) = self.selected else {
            return;
        };
        let root_id = self
            .scene
            .root()
            .and_then(|r| self.node_ids.get(r.index()).copied());
        if Some(node) == root_id {
            return;
        }
        let edit = Edit::RemoveTreeNode {
            tree: self.tree_id,
            node,
        };
        self.run_edit(edit, cx);
    }

    /// Inheritance status displayed on the node with this ID.
    #[must_use]
    pub fn base_mark(&self, node: NodeId) -> Option<BaseMark> {
        self.base_marks.get(&node).copied()
    }

    fn rebuild(&mut self, ws: &Workspace, marks: &HashMap<Selection, BaseMark>) {
        self.rebuild_suggestions(ws);
        self.base_marks.clear();
        let project = ws.project();
        let Some(tree) = project
            .attack_tree_idx(&self.tree_id)
            .and_then(|idx| project.attack_tree(idx))
        else {
            self.node_ids.clear();
            self.ghosts.clear();
            self.focused_ghost = None;
            self.fit_new_ghosts = false;
            return;
        };
        let root_label = tree
            .get(tree.root())
            .map_or_else(|| self.catalog.tr("tree-caption"), |n| n.label().to_owned());
        self.title = SharedString::from(root_label);

        let mut ids = vec![NodeId::new_v7(); tree.len()];
        for (idx, nid, _) in tree.iter() {
            ids[idx.index()] = nid;
            if let Some(&mark) = marks.get(&Selection::TreeNode(self.tree_id, nid)) {
                self.base_marks.insert(nid, mark);
            }
        }
        self.node_ids = ids;

        let residual = ws
            .cache()
            .evaluate_residual_tree(project, self.tree_id)
            .is_ok();
        let Some((scene, ghosts)) =
            detailed_tree_scene_with_ghosts(ws, self.tree_id, residual, &self.catalog)
        else {
            return;
        };
        self.fit_new_ghosts |= self.ghosts.is_empty() && !ghosts.is_empty();
        self.ghosts = ghosts
            .into_iter()
            .map(|(idx, ghost)| (idx.index(), ghost))
            .collect();
        if self
            .focused_ghost
            .is_some_and(|id| !self.ghosts.values().any(|ghost| ghost.suggestion_id == id))
        {
            self.focused_ghost = None;
        }
        self.scene = scene;
        if let Some(sel) = self.selected
            && !self.node_ids.contains(&sel)
        {
            self.selected = self
                .scene
                .root()
                .and_then(|r| self.node_ids.get(r.index()).copied());
        }
    }

    fn tokens(&self, cx: &Context<Self>) -> &Tokens {
        if cx.theme().is_dark() {
            &self.dark
        } else {
            &self.light
        }
    }
}

dock_panel!(TreeTab, "TreeTab");

fn canvas_tone_to_client(tone: Tone) -> ClientTone {
    match tone {
        Tone::Unrated => ClientTone::Unrated,
        Tone::VeryLow => ClientTone::VeryLow,
        Tone::Low => ClientTone::Low,
        Tone::Medium => ClientTone::Medium,
        Tone::High => ClientTone::High,
    }
}

fn paint_color(paint: Paint, t: &Tokens, dark_mode: bool) -> Hsla {
    match paint {
        Paint::Sheet => color(&t.sidebar),
        Paint::Panel => color(&t.surface),
        Paint::Ink => color(&t.ink),
        Paint::Graphite => color(&t.ink_muted),
        Paint::Rule => color(&t.line_strong),
        Paint::Wash => color(&t.raised),
        Paint::Accent => color(&t.accent),
        Paint::AccentWash => color(&t.accent_wash),
        Paint::Tone(tone) => tone_pill_colors(canvas_tone_to_client(tone), dark_mode, t).1,
    }
}

/// The kind on a card. A step is a word of the window's language; the gates
/// keep their logic symbols.
fn kind_label(kind: NodeKind, step: &SharedString) -> SharedString {
    match kind {
        NodeKind::Step => step.clone(),
        NodeKind::Gate(GateKind::Or) => "OR".into(),
        NodeKind::Gate(GateKind::And) => "AND".into(),
        NodeKind::Gate(GateKind::SeqAnd) => "SEQ".into(),
    }
}

impl Render for TreeTab {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.library.is_none() || self.company.showing {
            self.library_search = None;
        } else if self.library_search.is_none() {
            let hint = self.catalog.tr("workbench-tree-search");
            let input = cx.new(|cx| InputState::new(window, cx).placeholder(hint));
            let sub = cx.subscribe(&input, |this, input, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Change) {
                    let text = input.read(cx).value().to_string();
                    this.library_search(&text, cx);
                }
            });
            self.library_search = Some((input, sub));
        }
        let dark_mode = cx.theme().is_dark();
        let t = self.tokens(cx).clone();
        if self.zoom_anim.is_some() {
            let this = cx.entity().downgrade();
            window.on_next_frame(move |_, cx| {
                if let Some(this) = this.upgrade() {
                    this.update(cx, |this, cx| this.tick_zoom_anim(cx));
                }
            });
        }
        let list = self.painted_display_list();
        let zoom_pct = self.zoom_percent();
        let zoom = self.viewport.zoom;
        let detail = self.detail_mode.resolve(zoom);
        let level = self.catalog.tr(match detail {
            DetailLevel::Compact => "workbench-tree-detail-compact",
            DetailLevel::Factors => "workbench-tree-detail-factors",
            DetailLevel::Full => "workbench-tree-detail-full",
        });
        let detail_label = self.catalog.tr_with(
            match self.detail_mode {
                DetailMode::Auto => "workbench-tree-detail-auto",
                DetailMode::Pinned(_) => "workbench-tree-detail-pinned",
            },
            &[("level", &level)],
        );

        let root_id = self
            .scene
            .root()
            .and_then(|r| self.node_ids.get(r.index()).copied());
        let selected_pos = self
            .selected
            .and_then(|id| self.node_ids.iter().position(|n| *n == id));
        let is_selected_gate =
            selected_pos.is_some_and(|p| matches!(self.scene.kind(p as u32), NodeKind::Gate(_)));
        let can_edit = self.can_edit_nodes();
        let can_delete = can_edit && self.selected.is_some() && self.selected != root_id;

        let tr = |id: &str| self.catalog.tr(id);
        let tool_btn = |id: &'static str, label: &str, enabled: bool| {
            let mut el = div()
                .id(id)
                .pressable()
                .px_2()
                .py_0p5()
                .rounded_sm()
                .border_1()
                .border_color(color(&t.line_strong))
                .text_xs()
                .child(said(label.to_owned()));
            if enabled {
                el = el
                    .bg(color(&t.surface))
                    .text_color(color(&t.ink))
                    .cursor_pointer()
                    .hover(|style| style.bg(color(&t.accent_wash)))
                    .active(|style| style.bg(color(&t.raised)));
            } else {
                el = el.bg(color(&t.raised)).text_color(color(&t.ink_muted));
            }
            el
        };

        let toolbar = h_flex()
            .w_full()
            .gap_1p5()
            .px_3()
            .py_1p5()
            .bg(color(&t.raised))
            .border_b_1()
            .border_color(color(&t.line))
            .child(
                tool_btn("tree-add-step", &tr("tree-step"), can_edit).when(can_edit, |d| {
                    d.on_click(cx.listener(|this, _, _, cx| {
                        this.add_new(None, cx);
                    }))
                }),
            )
            .child(
                tool_btn("tree-add-or", &tr("tree-or"), can_edit).when(can_edit, |d| {
                    d.on_click(cx.listener(|this, _, _, cx| {
                        this.add_new(Some(GateKind::Or), cx);
                    }))
                }),
            )
            .child(
                tool_btn("tree-add-and", &tr("tree-and"), can_edit).when(can_edit, |d| {
                    d.on_click(cx.listener(|this, _, _, cx| {
                        this.add_new(Some(GateKind::And), cx);
                    }))
                }),
            )
            .child(
                tool_btn(
                    "tree-toggle-gate",
                    &tr("tree-cycle-gate"),
                    can_edit && is_selected_gate,
                )
                .when(can_edit && is_selected_gate, |d| {
                    d.on_click(cx.listener(|this, _, _, cx| {
                        this.cycle_selected_gate(cx);
                    }))
                }),
            )
            .child(
                tool_btn("tree-add-sibling", &tr("tree-sibling"), can_delete).when(
                    can_delete,
                    |d| {
                        d.on_click(cx.listener(|this, _, _, cx| {
                            this.add_new_sibling(cx);
                        }))
                    },
                ),
            )
            .children(self.fragment_save_button(cx))
            .child(
                tool_btn("tree-move-up", &tr("tree-up"), can_delete).when(can_delete, |d| {
                    d.on_click(cx.listener(|this, _, _, cx| this.move_selected(-1, cx)))
                }),
            )
            .child(
                tool_btn("tree-move-down", &tr("tree-down"), can_delete).when(can_delete, |d| {
                    d.on_click(cx.listener(|this, _, _, cx| this.move_selected(1, cx)))
                }),
            )
            .child(
                tool_btn("tree-delete-node", &tr("tree-delete"), can_delete).when(
                    can_delete,
                    |d| {
                        d.on_click(cx.listener(|this, _, _, cx| {
                            this.remove_selected_node(cx);
                        }))
                    },
                ),
            )
            .child(bar_sep(color(&t.line_strong)))
            .child(self.suggest_steps_button(&t, cx))
            .child(div().flex_1())
            .child(
                styled_chip(color(&t.surface), color(&t.line))
                    .text_color(color(&t.ink_muted))
                    .child(said(self.catalog.tr_with(
                        "tree-nodes",
                        &[("n", &self.scene.len().to_string())],
                    ))),
            )
            .child(
                tool_btn("tree-zoom-out", "-", true)
                    .aria_label(tr("tree-zoom-out"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.zoom_out(cx);
                    })),
            )
            .child(
                div()
                    .id("tree-zoom-reset")
                    .px_1p5()
                    .py_0p5()
                    .text_xs()
                    .text_color(color(&t.ink))
                    .cursor_pointer()
                    .pressable()
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.zoom_reset(cx);
                    }))
                    .child(said(format!("{zoom_pct}%"))),
            )
            .child(
                tool_btn("tree-zoom-in", "+", true)
                    .aria_label(tr("tree-zoom-in"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.zoom_in(cx);
                    })),
            )
            .child(
                tool_btn("tree-zoom-fit", &tr("tree-fit"), true).on_click(cx.listener(
                    |this, _, _, cx| {
                        this.fit(cx);
                    },
                )),
            )
            .child(
                tool_btn("tree-detail-mode", &detail_label, true)
                    .debug_selector(|| "tree-detail-mode".to_owned())
                    .pressable()
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.detail_mode = match this.detail_mode {
                            DetailMode::Auto => DetailMode::Pinned(DetailLevel::Compact),
                            DetailMode::Pinned(DetailLevel::Compact) => {
                                DetailMode::Pinned(DetailLevel::Factors)
                            }
                            DetailMode::Pinned(DetailLevel::Factors) => {
                                DetailMode::Pinned(DetailLevel::Full)
                            }
                            DetailMode::Pinned(DetailLevel::Full) => DetailMode::Auto,
                        };
                        cx.notify();
                    })),
            )
            .child(
                tool_btn("tree-library", &tr("tree-library"), true)
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_library(cx))),
            )
            .children(self.company_offer_controls(cx));

        let drawer = self
            .library
            .as_ref()
            .filter(|_| !self.company.showing)
            .map(|l| {
                let chip = |id: SharedString, label: String, on: bool| {
                    let base = if on {
                        styled_chip(color(&t.accent_wash), color(&t.accent))
                    } else {
                        styled_chip(color(&t.surface), color(&t.line))
                    };
                    base.id(id)
                        .aria_toggled(on.into())
                        .cursor_pointer()
                        .text_color(color(&t.ink))
                        .child(said(label))
                };
                let facets =
                    l.facet_choices(&self.catalog)
                        .into_iter()
                        .enumerate()
                        .map(|(i, name)| {
                            let on = name.starts_with('✓');
                            chip(format!("library-facet-{i}").into(), name, on)
                                .pressable()
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.library_toggle_facet(i, cx)
                                }))
                        });
                let picked = l.picked_row();
                let rows = l
                    .rows(&self.catalog)
                    .into_iter()
                    .enumerate()
                    .map(|(i, cells)| {
                        div()
                            .id(("library-row", i))
                            .px_2()
                            .py_1()
                            .text_xs()
                            .cursor_pointer()
                            .border_b_1()
                            .border_color(color(&t.line))
                            .when(picked == Some(i), |d| d.bg(color(&t.accent_wash)))
                            .child(said(cells.join("  ·  ")))
                            .pressable()
                            .aria_toggled((picked == Some(i)).into())
                            .on_click(
                                cx.listener(move |this, _, _, cx| this.library_pick(Some(i), cx)),
                            )
                    });
                let can_insert = can_edit && l.picked_item().is_some();
                let insert = tool_btn("library-insert", &tr("tree-library-insert"), can_insert)
                    .when(can_insert, |d| {
                        d.on_click(cx.listener(|this, _, _, cx| this.insert_library(cx)))
                    });
                let ratings = chip(
                    "library-ratings".into(),
                    tr("tree-library-ratings"),
                    self.library_ratings,
                )
                .pressable()
                .on_click(cx.listener(|this, _, _, cx| {
                    let on = !this.library_ratings;
                    this.library_set_ratings(on, cx);
                }));
                div()
                    .id("tree-library-drawer")
                    .w(px(300.))
                    .h_full()
                    .flex_shrink_0()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .p_2()
                    .overflow_y_scroll()
                    .bg(color(&t.raised))
                    .border_l_1()
                    .border_color(color(&t.line))
                    .text_color(color(&t.ink))
                    .child(
                        div()
                            .text_sm()
                            .font_semibold()
                            .child(said(tr("tree-library"))),
                    )
                    .children(self.company_switch(cx))
                    .children(self.library_search.as_ref().map(|(s, _)| Input::new(s)))
                    .child(h_flex().flex_wrap().gap_1().children(facets))
                    .child(div().flex().flex_col().children(rows))
                    .child(
                        div()
                            .text_xs()
                            .text_color(color(&t.ink_muted))
                            .child(said(l.preview(&self.catalog))),
                    )
                    .child(h_flex().gap_1().child(ratings).child(insert))
            });
        let drawer = drawer
            .map(IntoElement::into_any_element)
            .or_else(|| self.company_panel(&t, window, cx))
            .or_else(|| {
                self.suggestion_panel(&t, cx)
                    .map(IntoElement::into_any_element)
            });

        // Vector edge layer driven directly from `aegis_canvas::DisplayList`.
        let curves: Vec<(Point, Point, Point, Point, Hsla, f32)> = list
            .items
            .iter()
            .filter_map(|item| match item {
                Item::Curve {
                    from,
                    c1,
                    c2,
                    to,
                    stroke,
                } => Some((
                    *from,
                    *c1,
                    *c2,
                    *to,
                    paint_color(stroke.paint, &t, dark_mode),
                    stroke.width.max(1.0),
                )),
                _ => None,
            })
            .collect();

        let me = cx.entity();
        let edge_layer = canvas(
            move |bounds: Bounds<Pixels>, _, cx| {
                let size = Size::new(f32::from(bounds.size.width), f32::from(bounds.size.height));
                // Changes made while drawing do not draw again, so the size is
                // taken over right after this frame.
                let me = me.clone();
                cx.defer(move |cx| me.update(cx, |t, cx| t.measured(size, cx)));
            },
            move |bounds: Bounds<Pixels>, (), window, _cx| {
                let ox = bounds.origin.x;
                let oy = bounds.origin.y;
                for &(from, c1, c2, to, stroke_color, width) in &curves {
                    let mut pb = PathBuilder::stroke(px(width));
                    pb.move_to(point(ox + px(from.x), oy + px(from.y)));
                    pb.cubic_bezier_to(
                        point(ox + px(to.x), oy + px(to.y)),
                        point(ox + px(c1.x), oy + px(c1.y)),
                        point(ox + px(c2.x), oy + px(c2.y)),
                    );
                    if let Ok(path) = pb.build() {
                        window.paint_path(path, stroke_color);
                    }
                }
            },
        )
        .size_full()
        .absolute()
        .top_0()
        .left_0();

        let (ex_bg, ex_fg) = tone_pill_colors(ClientTone::Medium, dark_mode, &t);
        let scaled = |length| px(length * zoom);
        // A card has room for every detail. While it shows only the name and
        // the rating, larger text keeps it readable in a small tree.
        let text_scale = if detail == DetailLevel::Compact {
            2.0
        } else {
            1.0
        };
        let line_height = scaled(18.0 * text_scale);
        let cell = || {
            div()
                .min_w_0()
                .h(line_height)
                .line_height(line_height)
                .text_size(scaled(12.0 * text_scale))
                .truncate()
        };
        let row = || h_flex().flex_none().h(line_height).gap(scaled(4.0));

        // Interactive node layer positioned from `DisplayList` rects.
        let mut nodes_layer = div().size_full().relative().child(edge_layer);
        let focused_pos = self.focused_index().map(|idx| idx.index());
        let step = SharedString::from(self.catalog.tr("canvas-step").to_uppercase());
        for item in &list.items {
            let Item::Rect {
                rect,
                node: Some(v),
                stroke,
                ..
            } = item
            else {
                continue;
            };
            let pos = *v as usize;
            let Some(node_id) = self.node_id_at(pos) else {
                continue;
            };
            let label = SharedString::from(self.scene.label(*v).to_owned());
            let kind = kind_label(self.scene.kind(*v), &step);
            let style = self.scene.style(*v);
            let is_sel = focused_pos == Some(pos);
            let ghost = self.ghosts.get(&pos);
            let is_ghost = ghost.is_some();
            let simple_chrome = detail == DetailLevel::Compact && stroke.is_none();
            let is_critical = style.is_some_and(|s| s.critical);
            let tone_color = if is_ghost {
                color(&t.accent)
            } else {
                style
                    .map(|s| paint_color(Paint::Tone(s.tone), &t, dark_mode))
                    .unwrap_or_else(|| color(&t.line_strong))
            };
            let score = style
                .and_then(|s| s.score.clone())
                .unwrap_or_else(|| self.catalog.tr("workbench-tree-detail-unrated"));
            let excluded = style.and_then(|s| s.excluded.clone());
            let via = style.and_then(|s| s.via.clone());
            let capped = style.and_then(|s| s.capped.clone());
            let border = if is_sel || is_ghost {
                color(&t.accent)
            } else if is_critical {
                color(&t.ink)
            } else {
                color(&t.line_strong)
            };

            let mut rows = Vec::new();
            if detail != DetailLevel::Compact
                && let Some(annotation) = self.scene.node_detail(*v)
            {
                for (i, pair) in annotation.factors.chunks(2).enumerate() {
                    let mut factors = row();
                    for (column, factor) in pair.iter().enumerate() {
                        let index = i * 2 + column;
                        factors = factors.child(
                            cell()
                                .id(("tree-factor", index))
                                .debug_selector(move || {
                                    format!("tree-detail-factor-{node_id}-{index}")
                                })
                                .flex_1()
                                .child(said(factor.clone())),
                        );
                    }
                    if pair.len() == 1 {
                        factors = factors.child(div().flex_1());
                    }
                    rows.push(factors.into_any_element());
                }
                if detail == DetailLevel::Full {
                    for (group, pair) in [
                        ("feasibility", annotation.feasibility.as_ref()),
                        ("risk", annotation.risks.as_ref()),
                    ] {
                        for (index, text) in pair.into_iter().flatten().enumerate() {
                            rows.push(
                                cell()
                                    .id((group, index))
                                    .debug_selector(move || {
                                        format!("tree-detail-{group}-{node_id}-{index}")
                                    })
                                    .flex_none()
                                    .child(said(text.clone()))
                                    .into_any_element(),
                            );
                        }
                    }
                }
            }

            // Hover summary with the node's full detail (252): label, kind,
            // score, and any ceiling/exclusion/shared-step annotation.
            let tip_text = {
                let mut s = format!("{label} · {kind}");
                s.push_str(&format!("\n{score}"));
                if let Some(c) = &capped {
                    s.push_str(&format!("\n{c}"));
                }
                if let Some(e) = &excluded {
                    s.push_str(&format!("\n{e}"));
                }
                if let Some(v) = &via {
                    s.push_str(&format!("\n{v}"));
                }
                s
            };

            let words = speaking()
                .then(|| aegis_canvas::access::describe(&self.scene, *v))
                .flatten();
            let card = div()
                .id(("tree-node", pos))
                .when_some(words, |d, node| {
                    let mut text = node_sentence(&node, false, &self.catalog);
                    if is_ghost {
                        text = format!("{} {text}", self.catalog.tr("workbench-tree-proposed"));
                    }
                    d.role(Role::TreeItem)
                        .aria_label(text)
                        .aria_level(node.depth as usize + 1)
                        .aria_selected(is_sel)
                        .when(is_sel, |d| d.aria_active_descendant())
                })
                .tooltip(move |window, cx| {
                    Tooltip::new(SharedString::from(tip_text.clone())).build(window, cx)
                })
                .debug_selector(move || {
                    if is_ghost {
                        format!("tree-ghost-{node_id}")
                    } else {
                        format!("tree-committed-node-{node_id}")
                    }
                })
                .absolute()
                .left(px(rect.origin.x))
                .top(px(rect.origin.y))
                .w(px(rect.size.w))
                .h(px(rect.size.h))
                .flex()
                .when(!simple_chrome, |d| d.rounded_md())
                .overflow_hidden()
                .bg(if is_sel || is_ghost {
                    color(&t.accent_wash)
                } else {
                    color(&t.surface)
                })
                .when(!simple_chrome || is_sel || is_ghost, |d| {
                    let width = if is_ghost && is_sel { 2.0 } else { 1.0 };
                    d.border(px(width * zoom.min(1.0)))
                })
                .border_color(border)
                .cursor_pointer()
                .on_click(cx.listener(move |this, ev: &gpui::ClickEvent, window, cx| {
                    let other = this.rename.as_ref().is_some_and(|r| r.node != node_id);
                    if other && !this.commit_rename(window, cx) {
                        return;
                    }
                    if is_ghost {
                        window.focus(&this.focus_handle, cx);
                    }
                    this.select_node(node_id, cx);
                    if ev.click_count() == 2 {
                        this.begin_rename(window, cx);
                    }
                }))
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |this, _, window, cx| {
                        this.open_menu(node_id, window, cx);
                        cx.stop_propagation();
                    }),
                )
                .child(div().w(scaled(5.0)).h_full().flex_none().bg(tone_color))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .px(scaled(8.0))
                        .py(scaled(6.0))
                        .flex()
                        .flex_col()
                        .child(
                            row()
                                .items_start()
                                .when(detail == DetailLevel::Compact, |d| d.h(line_height * 2.0))
                                .child(
                                    cell()
                                        .flex_1()
                                        .when(detail == DetailLevel::Compact, |d| {
                                            d.h(line_height * 2.0).whitespace_normal().line_clamp(2)
                                        })
                                        .font_semibold()
                                        .text_color(color(&t.ink))
                                        .child(label),
                                )
                                .when_some(self.base_mark(node_id), |d, mark| {
                                    d.child(
                                        cell()
                                            .text_color(color(&t.ink_muted))
                                            .child(self.catalog.tr(mark.text_key())),
                                    )
                                })
                                .child(
                                    cell()
                                        .px(scaled(4.0))
                                        .when(!simple_chrome, |d| {
                                            d.rounded_sm().bg(color(&t.raised))
                                        })
                                        .text_color(color(&t.ink_muted))
                                        .child(kind),
                                )
                                .when(is_ghost, |d| {
                                    d.child(
                                        cell()
                                            .px(scaled(4.0))
                                            .rounded_sm()
                                            .bg(color(&t.surface))
                                            .text_color(color(&t.accent))
                                            .child(self.catalog.tr("workbench-tree-proposed")),
                                    )
                                }),
                        )
                        .child(
                            row()
                                .items_center()
                                .when(ghost.is_none_or(|g| g.feasibility.is_some()), |d| {
                                    d.child(
                                        cell()
                                            .flex_none()
                                            .text_color(color(&t.ink_muted))
                                            .child(score),
                                    )
                                })
                                .when_some(via, |d, v| {
                                    d.child(
                                        cell()
                                            .px(scaled(4.0))
                                            .rounded_sm()
                                            .bg(color(&t.raised))
                                            .text_color(color(&t.ink_muted))
                                            .child(v),
                                    )
                                })
                                .when_some(capped, |d, c| {
                                    d.child(
                                        cell()
                                            .id(("tree-capped", *v as usize))
                                            .px(scaled(4.0))
                                            .rounded_sm()
                                            .bg(color(&t.accent_wash))
                                            .text_color(color(&t.accent))
                                            .child(self.catalog.tr_with(
                                                "workbench-tree-capped",
                                                &[("control", &c)],
                                            )),
                                    )
                                })
                                .when_some(excluded, |d, _| {
                                    d.child(
                                        cell()
                                            .flex_none()
                                            .px(scaled(4.0))
                                            .rounded_sm()
                                            .bg(ex_bg)
                                            .text_color(ex_fg)
                                            .child(self.catalog.tr("grid-excluded-badge")),
                                    )
                                }),
                        )
                        .children(rows),
                );
            nodes_layer = nodes_layer.child(card);
        }

        let node_rect = |node: NodeId| {
            let at = self.position(node)?;
            list.items.iter().find_map(|item| match item {
                Item::Rect {
                    rect,
                    node: Some(v),
                    ..
                } if *v == at => Some(*rect),
                _ => None,
            })
        };
        if let Some(r) = &self.rename
            && let Some(rect) = node_rect(r.node)
        {
            nodes_layer = nodes_layer.child(
                div()
                    .id("tree-rename")
                    .absolute()
                    .left(px(rect.origin.x))
                    .top(px(rect.origin.y))
                    .w(px(rect.size.w.max(220.0)))
                    .occlude()
                    .bg(color(&t.surface))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(Input::new(&r.input)),
            );
        }
        if let Some(menu) = &self.menu
            && let Some(rect) = node_rect(menu.node)
        {
            let lines = self
                .menu_actions()
                .into_iter()
                .enumerate()
                .map(|(i, action)| {
                    div()
                        .id(("tree-menu-item", i))
                        .px_3()
                        .py_1()
                        .text_xs()
                        .cursor_pointer()
                        .when(i == menu.highlight, |d| d.bg(color(&t.accent_wash)))
                        .child(said(self.catalog.tr(action.text_key())))
                        .role(Role::Button)
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.run_action(action, window, cx);
                        }))
                });
            nodes_layer = nodes_layer.child(
                div()
                    .id("tree-node-menu")
                    .absolute()
                    .left(px(rect.origin.x))
                    .top(px(rect.bottom()))
                    .min_w(px(180.))
                    .py_1()
                    .rounded_md()
                    .border_1()
                    .border_color(color(&t.line_strong))
                    .bg(color(&t.surface))
                    .text_color(color(&t.ink))
                    .occlude()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .children(lines),
            );
        }

        let minimap = self.minimap().map(|map| {
            let list = map.render(&self.scene, &self.viewport);
            let boxes = list.items.into_iter().filter_map(|item| {
                let Item::Rect {
                    rect, fill, stroke, ..
                } = item
                else {
                    return None;
                };
                let el = div()
                    .absolute()
                    .left(px(rect.origin.x))
                    .top(px(rect.origin.y))
                    .w(px(rect.size.w.max(1.0)))
                    .h(px(rect.size.h.max(1.0)));
                let el = match fill {
                    Some(paint) => el.bg(paint_color(paint, &t, dark_mode)),
                    None => el,
                };
                Some(match stroke {
                    Some(s) => el
                        .border_1()
                        .border_color(paint_color(s.paint, &t, dark_mode)),
                    None => el,
                })
            });
            let origin = Rc::clone(&self.minimap_origin);
            let measure = canvas(
                move |bounds: Bounds<Pixels>, _, _| origin.set(bounds.origin),
                |_, (), _, _| {},
            )
            .size_full()
            .absolute()
            .top_0()
            .left_0();
            div()
                .id("tree-minimap")
                .debug_selector(|| "tree-minimap".to_owned())
                .absolute()
                .right(px(MINIMAP_INSET))
                .bottom(px(MINIMAP_INSET))
                .w(px(MINIMAP.w))
                .h(px(MINIMAP.h))
                .overflow_hidden()
                .bg(color(&t.surface))
                .border_1()
                .border_color(color(&t.line_strong))
                .occlude()
                .cursor_pointer()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, ev: &gpui::MouseDownEvent, _, cx| {
                        this.minimap_pointer(ev.position, cx);
                        cx.stop_propagation();
                    }),
                )
                .on_mouse_move(cx.listener(|this, ev: &gpui::MouseMoveEvent, _, cx| {
                    if ev.pressed_button == Some(MouseButton::Left) {
                        this.minimap_pointer(ev.position, cx);
                    }
                }))
                .child(measure)
                .children(boxes)
        });

        let sys_color = self
            .system_slot
            .and_then(|s| t.systems.get(s.saturating_sub(1) as usize))
            .map(|hex| color(hex));

        div()
            .id("tree-tab")
            .role(Role::Group)
            .aria_label(self.title.clone())
            .holds_keyboard(&self.focus_handle)
            .capture_key_down(cx.listener(|this, ev: &gpui::KeyDownEvent, window, cx| {
                if ev.keystroke.key == "escape" && this.dismiss_escape(window, cx) {
                    cx.stop_propagation();
                }
            }))
            .on_key_down(cx.listener(Self::on_key))
            .size_full()
            .flex()
            .flex_col()
            .bg(color(&t.sidebar))
            .text_color(color(&t.ink))
            .child(breadcrumb_bar(&self.breadcrumb, sys_color, &t))
            .child(toolbar)
            .children(self.find_bar().cloned())
            .children(self.fragment_save_bar(cx))
            .child(
                h_flex()
                    .flex_1()
                    .w_full()
                    .min_h_0()
                    .child(
                        div()
                            .id("tree-canvas-viewport")
                            .role(Role::Tree)
                            .aria_label(self.title.clone())
                            .debug_selector(|| "tree-canvas".to_owned())
                            .on_pinch(cx.listener(|this, ev: &gpui::PinchEvent, _, cx| {
                                this.zoom_by_pinch(ev.delta, cx);
                                cx.stop_propagation();
                            }))
                            .on_scroll(cx.listener(|this, ev: &gpui::ScrollEvent, _, cx| {
                                let d = ev.delta.pixel_delta(px(16.));
                                if ev.modifiers.control || ev.modifiers.secondary(cx) {
                                    let c = Point::new(
                                        this.viewport.size.w / 2.0,
                                        this.viewport.size.h / 2.0,
                                    );
                                    let f = (1.0 + f32::from(d.y) * 0.008).clamp(0.85, 1.18);
                                    this.zoom_at_animated(c, f, cx);
                                } else {
                                    this.pan(f32::from(d.x), f32::from(d.y), cx);
                                }
                            }))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, ev: &gpui::MouseDownEvent, _, cx| {
                                    this.menu = None;
                                    this.drag_start(ev.position);
                                    cx.notify();
                                }),
                            )
                            .on_mouse_move(cx.listener(|this, ev: &gpui::MouseMoveEvent, _, cx| {
                                if ev.pressed_button == Some(MouseButton::Left) {
                                    this.drag_to(ev.position, cx);
                                } else {
                                    this.drag_end();
                                }
                            }))
                            .on_mouse_up(
                                MouseButton::Left,
                                cx.listener(|this, _, _, _| this.drag_end()),
                            )
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .relative()
                            .overflow_hidden()
                            .bg(color(&t.sidebar))
                            .child(nodes_layer)
                            .when_some(minimap, |d, m| d.child(m)),
                    )
                    .when_some(drawer, |d, x| d.child(x)),
            )
    }
}
