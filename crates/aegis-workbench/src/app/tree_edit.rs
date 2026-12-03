//! Direct editing on the attack tree canvas (`187-tree-tab`): inline rename,
//! the node menu (right click or Shift+F10) and dragging to pan.

use aegis_canvas::NodeKind;
use aegis_client::commands::Edit;
use aegis_model::{GateKind, NodeId};
use gpui::{App, AppContext as _, Context, Entity, Pixels, Point, Subscription, Window};
use gpui_component::input::{InputEvent, InputState};

use super::tree_tab::TreeTab;

/// An inline rename in progress.
pub(super) struct Rename {
    pub(super) node: NodeId,
    initial: String,
    pub(super) input: Entity<InputState>,
    _sub: Subscription,
}

/// The open node menu.
pub(super) struct NodeMenu {
    pub(super) node: NodeId,
    pub(super) highlight: usize,
}

/// One line of the node menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NodeAction {
    /// Edit the node's text in place.
    Rename,
    /// A new attack step under the gate.
    AddStep,
    /// A new OR gate under the gate.
    AddOr,
    /// A new AND gate under the gate.
    AddAnd,
    /// OR, AND, SEQ.
    CycleGate,
    /// A new step right after this node.
    AddSibling,
    /// Earlier among its siblings.
    MoveUp,
    /// Later among its siblings.
    MoveDown,
    /// Remove the node and what is below it.
    Delete,
}

impl NodeAction {
    pub(super) fn text_key(self) -> &'static str {
        match self {
            Self::Rename => "workbench-tree-rename",
            Self::AddStep => "workbench-tree-add-step",
            Self::AddOr => "workbench-tree-add-or",
            Self::AddAnd => "workbench-tree-add-and",
            Self::CycleGate => "workbench-tree-cycle-gate",
            Self::AddSibling => "workbench-tree-add-sibling",
            Self::MoveUp => "workbench-tree-move-up",
            Self::MoveDown => "workbench-tree-move-down",
            Self::Delete => "workbench-tree-delete",
        }
    }
}

impl TreeTab {
    /// Whether a node's text is being edited.
    #[must_use]
    pub fn is_renaming(&self) -> bool {
        self.rename.is_some()
    }

    /// Opens the inline editor on the selected node. Returns whether it opened.
    pub fn begin_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !self.can_edit_nodes() {
            return false;
        }
        let Some((node, v)) = self.selected.and_then(|n| Some((n, self.position(n)?))) else {
            return false;
        };
        let initial = self.scene.label(v).to_owned();
        let input = cx.new(|cx| InputState::new(window, cx).default_value(initial.clone()));
        // All selected, so typing replaces the name.
        input.update(cx, |s, cx| {
            s.focus(window, cx);
            s.select_all(window, cx);
        });
        let sub = cx.subscribe_in(&input, window, |this, _, ev: &InputEvent, w, cx| match ev {
            InputEvent::PressEnter { .. } => {
                this.commit_rename(w, cx);
            }
            InputEvent::Change => this.notify_dirty(cx),
            _ => {}
        });
        self.menu = None;
        self.rename = Some(Rename {
            node,
            initial,
            input,
            _sub: sub,
        });
        cx.notify();
        true
    }

    /// Replaces the text of the open rename without committing it, as typing
    /// does.
    pub fn set_rename_text(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(r) = &self.rename else {
            return;
        };
        let text = text.to_owned();
        r.input.update(cx, |s, cx| s.set_value(text, window, cx));
        self.notify_dirty(cx);
    }

    /// The node and its new text, while the open rename changes it.
    pub(super) fn rename_draft(&self, cx: &App) -> Option<(NodeId, String)> {
        let r = self.rename.as_ref()?;
        let value = r.input.read(cx).value().to_string();
        (value != r.initial).then_some((r.node, value))
    }

    /// Whether this tab holds a rename that is not in the project yet.
    #[must_use]
    pub fn has_pending_edit(&self, cx: &App) -> bool {
        self.rename_draft(cx).is_some()
    }

    /// Applies the rename. A refused one (an empty name) keeps the editor open
    /// and returns `false`.
    pub fn commit_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if let Some((node, label)) = self.rename_draft(cx) {
            let edit = Edit::RenameTreeNode {
                tree: self.tree_id(),
                node,
                label,
            };
            if !self.run_edit(edit, cx) {
                return false;
            }
        }
        self.cancel_rename(window, cx);
        true
    }

    /// Closes the editor and drops its text.
    pub fn cancel_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.rename.take().is_some() {
            window.focus(&self.focus_handle, cx);
            self.notify_dirty(cx);
            cx.notify();
        }
    }

    /// Closes the editor after the workbench committed its text.
    pub(super) fn clear_rename(&mut self, cx: &mut Context<Self>) {
        self.rename = None;
        cx.notify();
    }

    /// Tells the workbench whether closing it would lose typed text.
    pub(super) fn notify_dirty(&self, cx: &mut Context<Self>) {
        let dirty = self.has_pending_edit(cx);
        let id = cx.entity_id();
        let _ = self
            .workbench
            .update(cx, |w, cx| w.set_tab_editor_dirty(id, dirty, cx));
    }

    /// The actions of the open node menu, or none.
    #[must_use]
    pub fn menu_actions(&self) -> Vec<NodeAction> {
        use NodeAction as A;
        let Some(menu) = &self.menu else {
            return Vec::new();
        };
        let mut actions = vec![A::Rename];
        if self
            .position(menu.node)
            .is_some_and(|v| matches!(self.scene.kind(v), NodeKind::Gate(_)))
        {
            actions.extend([A::AddStep, A::AddOr, A::AddAnd, A::CycleGate]);
        }
        if self.position(menu.node)
            != self
                .scene
                .root()
                .and_then(|r| u32::try_from(r.index()).ok())
        {
            actions.extend([A::AddSibling, A::MoveUp, A::MoveDown, A::Delete]);
        }
        actions
    }

    /// Selects `node` and opens its menu. A read-only tree has none.
    pub fn open_menu(&mut self, node: NodeId, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_edit_nodes()
            || self.position(node).is_none()
            || !self.commit_rename(window, cx)
        {
            return;
        }
        self.select_node(node, cx);
        window.focus(&self.focus_handle, cx);
        self.menu = Some(NodeMenu { node, highlight: 0 });
        cx.notify();
    }

    /// Runs one menu line on the menu's node and closes the menu.
    pub fn run_action(&mut self, action: NodeAction, window: &mut Window, cx: &mut Context<Self>) {
        use NodeAction as A;
        if self.menu.take().is_none() {
            return;
        }
        cx.notify();
        match action {
            A::Rename => {
                self.begin_rename(window, cx);
            }
            A::AddStep => self.add_child(None, "New attack step", cx),
            A::AddOr => self.add_child(Some(GateKind::Or), "New OR gate", cx),
            A::AddAnd => self.add_child(Some(GateKind::And), "New AND gate", cx),
            A::CycleGate => self.cycle_selected_gate(cx),
            A::AddSibling => self.add_sibling("New attack step", cx),
            A::MoveUp => self.move_selected(-1, cx),
            A::MoveDown => self.move_selected(1, cx),
            A::Delete => self.remove_selected_node(cx),
        }
    }

    /// Arrows, Enter and Escape while the menu is open.
    pub(super) fn menu_key(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        let actions = self.menu_actions();
        let Some(menu) = &mut self.menu else {
            return;
        };
        match key {
            "up" => menu.highlight = menu.highlight.checked_sub(1).unwrap_or(actions.len() - 1),
            "down" => menu.highlight = (menu.highlight + 1) % actions.len(),
            "enter" => {
                if let Some(&action) = actions.get(menu.highlight) {
                    self.run_action(action, window, cx);
                }
            }
            "escape" => self.menu = None,
            _ => return,
        }
        cx.stop_propagation();
        cx.notify();
    }

    /// Starts dragging the canvas at `at`.
    pub fn drag_start(&mut self, at: Point<Pixels>) {
        self.drag = Some(at);
    }

    /// Moves the content with the pointer while dragging.
    pub fn drag_to(&mut self, to: Point<Pixels>, cx: &mut Context<Self>) {
        if let Some(from) = self.drag {
            self.drag = Some(to);
            self.pan(f32::from(to.x - from.x), f32::from(to.y - from.y), cx);
        }
    }

    /// Ends a drag.
    pub fn drag_end(&mut self) {
        self.drag = None;
    }
}
