//! The dock panels of the skeleton. They only show what `aegis-client` and
//! the project already computed.

use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use aegis_client::base::{BaseField, BaseMark, missing_system_parts};
use aegis_client::explorer::{ExplorerKey, ExplorerMode, ExplorerRow, Folder, Mark, row_commands};
use aegis_client::i18n::Catalog;
use aegis_client::templates::template_of;
use aegis_client::view::Selection;
use aegis_model::library::LibraryPack;
use gpui::prelude::FluentBuilder as _;
use gpui::{
    App, AppContext as _, Context, Div, Entity, FocusHandle, InteractiveElement as _, IntoElement,
    Keystroke, ListState, MouseButton, ParentElement as _, Render, Role, SharedString, Stateful,
    StatefulInteractiveElement as _, Styled as _, WeakEntity, Window, div, list, px,
};
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::input::{Input, InputState};
use gpui_component::kbd::Kbd;
use gpui_component::menu::{ContextMenuExt as _, DropdownMenu as _, PopupMenu, PopupMenuItem};
use gpui_component::{
    ActiveTheme as _, Icon, IconName, Sizable as _, StyledExt as _, h_flex, v_flex,
};

use super::color;
use super::icons::{explorer_row_icon, lucide_icon};
use super::widgets::{
    HoldsKeyboard as _, Pressable as _, ROW_HEIGHT, fit_rows, reveal_row, rows_in_view, said,
};
use super::workbench::Workbench;
use crate::theme::{Tokens, dark, light};

/// Closes a specific center tab by its entity ID.
#[derive(gpui::Action, Clone, PartialEq, serde::Deserialize)]
#[action(namespace = workbench_tabs, no_json)]
pub(super) struct CloseTabByEntity {
    pub entity_id: u64,
}

/// Closes every center tab except the one with `entity_id`.
#[derive(gpui::Action, Clone, PartialEq, serde::Deserialize)]
#[action(namespace = workbench_tabs, no_json)]
pub(super) struct CloseOtherTabsFor {
    pub entity_id: u64,
}

gpui::actions!(workbench_tabs, [CloseAllTabs]);

/// Renders a center tab's title with a right-click context menu (Close /
/// Close Others / Close All) and middle-click to close.
pub(super) fn render_center_tab_title(
    title: SharedString,
    entity_id: u64,
    focus_handle: FocusHandle,
) -> impl IntoElement {
    use gpui_component::menu::ContextMenuExt as _;
    div()
        .id(("center-tab-title", entity_id))
        .flex()
        .items_center()
        .h_full()
        .on_mouse_down(MouseButton::Middle, move |_, window, cx| {
            cx.stop_propagation();
            window.focus(&focus_handle, cx);
            window.dispatch_action(Box::new(CloseTabByEntity { entity_id }), cx);
        })
        .context_menu(move |menu, _, cx| {
            let menu = menu
                .menu(
                    word("tab-close", cx),
                    Box::new(CloseTabByEntity { entity_id }),
                )
                .menu(
                    word("tab-close-others", cx),
                    Box::new(CloseOtherTabsFor { entity_id }),
                );
            menu.separator()
                .menu(word("tab-close-all", cx), Box::new(CloseAllTabs))
        })
        .child(said(title))
}

/// Adds "Close Others" and "Close All" to the tab bar's `...` dropdown menu.
pub(super) fn center_tab_dropdown_menu(
    menu: gpui_component::menu::PopupMenu,
    entity_id: u64,
    cx: &App,
) -> gpui_component::menu::PopupMenu {
    menu.menu(
        word("tab-close-others", cx),
        Box::new(CloseOtherTabsFor { entity_id }),
    )
    .menu(word("tab-close-all", cx), Box::new(CloseAllTabs))
}

/// The catalog of the open window, for the tab menus: a panel title is
/// drawn by the dock, which knows no catalog.
pub(super) struct WindowWords(pub(super) Rc<Catalog>);

impl gpui::Global for WindowWords {}

/// The message `id` in the language of the window, or `id` before one is open.
fn word(id: &str, cx: &App) -> String {
    cx.try_global::<WindowWords>()
        .map_or_else(|| id.to_owned(), |words| words.0.tr(id))
}

/// Implements the dock panel traits for a view with a `focus_handle` and a
/// `title` field. Center tabs (2-arg form) get right-click close, middle-click
/// close, and "Close Others" / "Close All" in the `...` menu. Permanent side
/// and bottom docks pass `, dock` so they stay unclosable.
macro_rules! dock_panel {
    ($ty:ty, $name:expr) => {
        impl gpui_component::dock::BasePanel for $ty {
            fn panel_name(&self) -> &'static str {
                $name
            }
        }
        impl gpui_component::dock::Panel for $ty {
            fn title(
                &mut self,
                _: &mut gpui::Window,
                cx: &mut gpui::Context<Self>,
            ) -> impl gpui::IntoElement {
                crate::app::panels::render_center_tab_title(
                    self.title.clone(),
                    cx.entity_id().as_u64(),
                    self.focus_handle.clone(),
                )
            }

            fn dropdown_menu(
                &mut self,
                menu: gpui_component::menu::PopupMenu,
                _: &mut gpui::Window,
                cx: &mut gpui::Context<Self>,
            ) -> gpui_component::menu::PopupMenu {
                crate::app::panels::center_tab_dropdown_menu(menu, cx.entity_id().as_u64(), cx)
            }
        }
        impl gpui::EventEmitter<gpui_component::dock::PanelEvent> for $ty {}
        impl gpui::Focusable for $ty {
            fn focus_handle(&self, _: &gpui::App) -> gpui::FocusHandle {
                self.focus_handle.clone()
            }
        }
    };
    ($ty:ty, $name:expr, dock) => {
        impl gpui_component::dock::BasePanel for $ty {
            fn panel_name(&self) -> &'static str {
                $name
            }

            fn closable(&self, _: &gpui::App) -> bool {
                false
            }
        }
        impl gpui_component::dock::Panel for $ty {
            fn title(
                &mut self,
                _: &mut gpui::Window,
                _: &mut gpui::Context<Self>,
            ) -> impl gpui::IntoElement {
                self.title.clone()
            }
        }
        impl gpui::EventEmitter<gpui_component::dock::PanelEvent> for $ty {}
        impl gpui::Focusable for $ty {
            fn focus_handle(&self, _: &gpui::App) -> gpui::FocusHandle {
                self.focus_handle.clone()
            }
        }
    };
}
pub(super) use dock_panel;

/// The explorer dock: one line per [`ExplorerRow`]. Clicks, drags and drops
/// go to the [`Workbench`], which owns the explorer state.
pub struct ExplorerPanel {
    focus_handle: FocusHandle,
    title: SharedString,
    filter: Entity<InputState>,
    mode: ExplorerMode,
    rows: Vec<ExplorerRow>,
    /// Which of the rows, and the Base library below them, are in view.
    list: ListState,
    selected: Option<ExplorerKey>,
    base_marks: Arc<HashMap<Selection, BaseMark>>,
    base_counts: HashMap<ExplorerKey, (usize, usize)>,
    base_pack: Option<Arc<LibraryPack>>,
    base_entries: Vec<(usize, SharedString)>,
    base_expanded: bool,
    base_selected: Option<usize>,
    workbench: WeakEntity<Workbench>,
    light: Tokens,
    dark: Tokens,
}

impl ExplorerPanel {
    pub fn new(
        title: SharedString,
        filter: Entity<InputState>,
        workbench: WeakEntity<Workbench>,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            focus_handle: cx.focus_handle().tab_stop(true),
            title,
            filter,
            mode: ExplorerMode::Project,
            rows: Vec::new(),
            list: rows_in_view(),
            selected: None,
            base_marks: Arc::default(),
            base_counts: HashMap::new(),
            base_pack: None,
            base_entries: Vec::new(),
            base_expanded: false,
            base_selected: None,
            workbench,
            light: light(),
            dark: dark(),
        }
    }

    /// Shows `rows` with `selected` highlighted in `mode`.
    pub fn set_rows(
        &mut self,
        mode: ExplorerMode,
        rows: Vec<ExplorerRow>,
        selected: Option<ExplorerKey>,
        cx: &mut Context<Self>,
    ) {
        self.mode = mode;
        self.rows = rows;
        fit_rows(&self.list, self.rows.len() + 1);
        if self.selected != selected
            && let Some(ix) = self.rows.iter().position(|r| Some(r.key) == selected)
        {
            reveal_row(&self.list, ix, ROW_HEIGHT);
        }
        self.selected = selected;
        cx.notify();
    }

    /// The rows shown.
    pub fn rows(&self) -> &[ExplorerRow] {
        &self.rows
    }

    /// Shows the inherited or overridden mark of each part made from a template.
    pub fn set_base_marks(
        &mut self,
        marks: Arc<HashMap<Selection, BaseMark>>,
        counts: HashMap<ExplorerKey, (usize, usize)>,
        cx: &mut Context<Self>,
    ) {
        self.base_marks = marks;
        self.base_counts = counts;
        cx.notify();
    }

    /// Inherited and overridden counts for a displayed folder.
    #[must_use]
    pub fn base_counts(&self, key: ExplorerKey) -> (usize, usize) {
        self.base_counts.get(&key).copied().unwrap_or_default()
    }

    /// The base mark shown for `sel`, if it was made from a template.
    #[must_use]
    pub fn base_mark(&self, sel: Selection) -> Option<BaseMark> {
        self.base_marks.get(&sel).copied()
    }

    pub(super) fn set_base_pack(&mut self, pack: &Arc<LibraryPack>, cx: &mut Context<Self>) {
        if self
            .base_pack
            .as_ref()
            .is_some_and(|active| Arc::ptr_eq(active, pack))
        {
            return;
        }
        self.base_entries = pack
            .items()
            .iter()
            .enumerate()
            .filter(|(_, item)| item.system.is_some())
            .map(|(index, item)| (index, item.name.clone().into()))
            .collect();
        self.base_pack = Some(Arc::clone(pack));
        self.base_selected = None;
        cx.notify();
    }

    /// System template entries in the active Base pack.
    pub fn base_entries(&self) -> &[(usize, SharedString)] {
        &self.base_entries
    }

    /// Selects a template from the displayed pack.
    pub fn select_base_template(
        &mut self,
        pack: &Arc<LibraryPack>,
        item: usize,
        cx: &mut Context<Self>,
    ) {
        if self
            .base_pack
            .as_ref()
            .is_some_and(|active| Arc::ptr_eq(active, pack))
            && self.base_entries.iter().any(|(index, _)| *index == item)
        {
            self.base_selected = Some(item);
            cx.notify();
        }
    }

    /// Selected system template in the Base folder.
    pub fn base_selection(&self) -> Option<usize> {
        self.base_selected
    }

    /// Row `ix` of the Explorer.
    fn line(&self, ix: usize, r: &ExplorerRow, cx: &Context<Self>) -> impl IntoElement + use<> {
        let t = if cx.theme().is_dark() {
            &self.dark
        } else {
            &self.light
        };
        let base = match r.key {
            ExplorerKey::Element(_, _, sel) => self.base_mark(sel),
            _ => None,
        };
        let picked = (self.selected == Some(r.key)).then(|| {
            let beside =
                |rows: &[ExplorerRow]| rows.iter().filter(|o| o.parent == r.parent).count();
            let place = (beside(&self.rows[..=ix]), beside(&self.rows));
            (SharedString::from(word("explorer-row-menu", cx)), place)
        });
        let (inherited, overridden) = self.base_counts(r.key);
        let subtotals = [
            ("base-count-inherited", inherited),
            ("base-count-overridden", overridden),
        ]
        .into_iter()
        .filter(|&(_, count)| count > 0)
        .filter_map(|(key, count)| {
            let words = &self.workbench.upgrade()?.read(cx).catalog;
            Some(words.tr_with(key, &[("count", &count.to_string())]))
        })
        .collect();
        row(ix, r, picked, base, subtotals, t, &self.workbench)
    }

    fn base_folder(&self, cx: &Context<Self>) -> Option<Div> {
        let wb = self.workbench.upgrade()?;
        let workbench = wb.read(cx);
        let pack = self.base_pack.as_ref()?;
        let catalog = &workbench.catalog;
        let tr = |key| catalog.tr(key);
        let folder = div().child(
            base_button("base-folder", tr("explorer-base-folder"))
                .flex()
                .items_center()
                .gap_1()
                .child(
                    Icon::new(if self.base_expanded {
                        IconName::ChevronDown
                    } else {
                        IconName::ChevronRight
                    })
                    .xsmall(),
                )
                .pressable()
                .on_click(cx.listener(|p, _, _, cx| {
                    p.base_expanded = !p.base_expanded;
                    cx.notify();
                })),
        );
        if !self.base_expanded {
            return Some(folder);
        }
        let weak = self.workbench.clone();
        let mut contents = div()
            .pl_4()
            .child(div().px_2().text_xs().child(said(
                catalog.tr_with("explorer-base-version", &[("version", pack.pack_version())]),
            )))
            .child(
                base_button("base-load", tr("explorer-base-load"))
                    .pressable()
                    .on_click(move |_, window, cx| {
                        on_workbench(&weak, window, cx, Workbench::prompt_base_library)
                    }),
            )
            .children(self.base_entries.iter().map(|(item, label)| {
                let item = *item;
                let pack = Arc::clone(pack);
                base_button(("base-template", item), label.clone())
                    .when(self.base_selected == Some(item), |d| d.font_semibold())
                    .pressable()
                    .on_click(
                        cx.listener(move |p, _, _, cx| p.select_base_template(&pack, item, cx)),
                    )
            }));
        let target = workbench.base_target();
        if let Some((_, name)) = target {
            contents = contents.child(div().px_2().text_xs().child(said(
                catalog.tr_with("explorer-base-target", &[("name", name)]),
            )));
        }
        if workbench.read_only().is_none() {
            if let Some(item) = self.base_selected {
                contents = contents.child(self.base_action(
                    "base-derive-new",
                    tr("explorer-base-derive-new"),
                    pack,
                    move |w, cx| {
                        w.derive_system(item, cx);
                    },
                ));
            }
            if let Some((system, _)) = target {
                let project = workbench.workspace().project();
                if template_of(project, system).is_some() {
                    contents =
                        contents
                            .child(self.base_action(
                                "base-detach",
                                tr("explorer-base-detach"),
                                pack,
                                move |w, cx| {
                                    w.detach_base(system, cx);
                                },
                            ))
                            .children(missing_system_parts(project, system).into_iter().map(
                                |part| {
                                    let name =
                                        part.base.get(&BaseField::Name).unwrap_or(&part.part);
                                    let label =
                                        catalog.tr_with("explorer-base-readd", &[("name", name)]);
                                    let link = part.id;
                                    self.base_action(
                                        format!("base-readd-{link}"),
                                        label,
                                        pack,
                                        move |w, cx| {
                                            w.readd_base_part(system, link, cx);
                                        },
                                    )
                                },
                            ));
                } else if let Some(item) = self.base_selected {
                    contents = contents
                        .child(self.base_action(
                            "base-derive-into",
                            tr("explorer-base-derive-into"),
                            pack,
                            move |w, cx| {
                                w.derive_into_system(item, system, cx);
                            },
                        ))
                        .child(
                            div()
                                .px_2()
                                .text_xs()
                                .child(said(tr("explorer-base-copies"))),
                        );
                }
            }
        }
        Some(folder.child(contents))
    }

    fn base_action(
        &self,
        id: impl Into<gpui::ElementId>,
        label: String,
        pack: &Arc<LibraryPack>,
        action: impl Fn(&mut Workbench, &mut Context<Workbench>) + 'static,
    ) -> Stateful<Div> {
        let wb = self.workbench.clone();
        let pack = Arc::clone(pack);
        base_button(id, label)
            .pressable()
            .on_click(move |_, window, cx| {
                on_workbench(&wb, window, cx, |w, _, cx| {
                    if Arc::ptr_eq(w.library(), &pack) {
                        action(w, cx);
                    }
                });
            })
    }
}

dock_panel!(ExplorerPanel, "ExplorerPanel", dock);

fn base_button(id: impl Into<gpui::ElementId>, label: impl Into<SharedString>) -> Stateful<Div> {
    div()
        .id(id)
        .px_2()
        .py_0p5()
        .cursor_pointer()
        .child(said(label.into()))
}

/// What a dragged component looks like under the pointer.
struct DragLabel(SharedString);

impl Render for DragLabel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        div()
            .px_2()
            .py_0p5()
            .text_sm()
            .bg(theme.background)
            .border_1()
            .border_color(theme.border)
            .child(said(self.0.clone()))
    }
}

/// Runs `f` on the workbench, if it is still open.
fn on_workbench(
    wb: &WeakEntity<Workbench>,
    window: &mut Window,
    cx: &mut App,
    f: impl FnOnce(&mut Workbench, &mut Window, &mut Context<Workbench>),
) {
    let _ = wb.update(cx, |w, cx| f(w, window, cx));
}

fn menu_item(
    wb: &WeakEntity<Workbench>,
    label: String,
    f: impl Fn(&mut Workbench, &mut Window, &mut Context<Workbench>) + 'static,
) -> PopupMenuItem {
    let wb = wb.clone();
    PopupMenuItem::new(label).on_click(move |_, window, cx| on_workbench(&wb, window, cx, &f))
}

/// What can be done with row `key`: open it, or one of its commands.
fn row_menu(
    mut menu: PopupMenu,
    key: ExplorerKey,
    wb: &WeakEntity<Workbench>,
    cx: &App,
) -> PopupMenu {
    let Some(entity) = wb.upgrade() else {
        return menu;
    };
    let w = entity.read(cx);
    if !matches!(key, ExplorerKey::System(_) | ExplorerKey::Unassigned) {
        let label = w.catalog.tr("cmd-open-selected");
        menu = menu.item(menu_item(wb, label, move |w, window, cx| {
            w.open(key, window, cx);
        }));
    }
    if w.read_only().is_some() {
        return menu;
    }
    for (label, c) in row_commands(w.workspace().project(), key, &w.catalog) {
        let removes = c.removes;
        let entry = menu_item(wb, label, move |w, window, cx| {
            w.run_command(&c, window, cx);
        });
        menu = menu.item(if removes { entry.danger() } else { entry });
    }
    menu
}

/// One explorer line: chevron, icon, label, link mark, base mark, system square,
/// lint dot, count and, on the selected line, the button of its menu. `picked`
/// is what that button is called, and which of how many lines beside each other
/// this is; a screen reader reads out the selected line only.
fn row(
    ix: usize,
    r: &ExplorerRow,
    picked: Option<(SharedString, (usize, usize))>,
    base: Option<BaseMark>,
    subtotals: Vec<String>,
    t: &Tokens,
    wb: &WeakEntity<Workbench>,
) -> impl IntoElement + use<> {
    let key = r.key;
    let selected = picked.is_some();
    let (menu_wb, more_wb, pick) = (wb.clone(), wb.clone(), wb.clone());
    let ink = color(&t.ink);
    let grey = color(&t.line_strong);
    let chevron = div().w(px(14.)).flex_none().when(r.has_children, |d| {
        let wb = wb.clone();
        let name = if r.expanded {
            IconName::ChevronDown
        } else {
            IconName::ChevronRight
        };
        d.child(Icon::new(name).xsmall())
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                cx.stop_propagation();
                on_workbench(&wb, window, cx, |w, _, cx| w.toggle(key, cx));
            })
    });
    let square = match (key, r.system_slot) {
        (_, Some(slot)) => {
            let c = t
                .systems
                .get(usize::from(slot).saturating_sub(1))
                .map_or(grey, |h| color(h));
            Some(div().size(px(8.)).flex_none().bg(c))
        }
        (ExplorerKey::Unassigned, None) => {
            Some(div().size(px(8.)).flex_none().border_1().border_color(grey))
        }
        _ => None,
    };
    let dot = match r.mark {
        Mark::None => None,
        Mark::Warning => Some(color(&t.warning)),
        Mark::Error => Some(color(&t.error)),
    }
    .map(|c| div().size(px(6.)).flex_none().rounded_full().bg(c));
    let count = r.count.map(|n| {
        let c = if n > 0 { ink } else { grey };
        div().text_color(c).child(n.to_string())
    });
    let (click, drop) = (wb.clone(), wb.clone());
    let draggable = matches!(
        key,
        ExplorerKey::Element(_, Folder::Components, Selection::Component(_))
    );
    let target = matches!(
        key,
        ExplorerKey::System(_) | ExplorerKey::Unassigned | ExplorerKey::Folder(..)
    );
    let label = SharedString::from(r.label.clone());
    let wash = color(&t.accent_wash);
    let hover_bg = color(&t.raised);
    let guide_color = color(&t.line);
    let icon_color = if selected {
        color(&t.accent)
    } else {
        color(&t.ink_muted)
    };
    let guides = (0..r.depth).map(|_| {
        div()
            .w(px(14.))
            .h(px(24.))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .child(div().w(px(1.)).h_full().bg(guide_color))
    });
    let words = match r.count {
        Some(n) => format!("{label}, {n}"),
        None => label.to_string(),
    };
    div()
        .id(ix)
        .debug_selector(|| format!("explorer-row-{ix}"))
        .role(Role::TreeItem)
        .aria_label(words)
        .aria_level(usize::from(r.depth) + 1)
        .aria_selected(selected)
        .when(r.has_children, |d| d.aria_expanded(r.expanded))
        .when_some(picked.as_ref(), |d, (_, (at, of))| {
            d.aria_active_descendant()
                .aria_position_in_set(*at)
                .aria_size_of_set(*of)
        })
        .flex()
        .items_center()
        .gap_1()
        .mx_1()
        .pl_1()
        .pr_2()
        .py_0p5()
        .rounded_md()
        .cursor_pointer()
        .when(selected, |d| d.bg(wash).font_medium())
        .when(!selected, |d| d.hover(move |s| s.bg(hover_bg)))
        .children(guides)
        .child(chevron)
        .child(explorer_row_icon(r).small().text_color(icon_color))
        .child(div().truncate().child(label.clone()))
        .when(r.linked, |d| d.child("\u{21e2}"))
        .children(base.map(|m| {
            let text = match m {
                BaseMark::Inherited => "\u{21b3}",
                BaseMark::Overridden => "\u{21b3}\u{2022}",
            };
            div().text_color(color(&t.ink_muted)).child(text)
        }))
        .children(square)
        .child(div().flex_1())
        .children(dot)
        .children(subtotals.into_iter().map(|text| {
            div()
                .flex_none()
                .text_xs()
                .text_color(color(&t.ink_muted))
                .child(text)
        }))
        .children(count)
        .children(picked.map(|(name, _)| {
            Button::new("explorer-row-menu")
                .ghost()
                .xsmall()
                .icon(IconName::Ellipsis)
                .accessibility_label(name)
                .dropdown_menu(move |menu, _, cx| row_menu(menu, key, &more_wb, cx))
        }))
        .on_mouse_down(MouseButton::Right, move |_, window, cx| {
            on_workbench(&pick, window, cx, |w, _, cx| w.select(key, cx));
        })
        .on_click(move |ev, window, cx| {
            let open = ev.click_count() >= 2;
            on_workbench(&click, window, cx, |w, window, cx| {
                if open {
                    w.open(key, window, cx)
                } else {
                    w.select(key, cx)
                }
            });
        })
        .when(draggable, |d| {
            d.on_drag(key, move |_, _, _, cx| cx.new(|_| DragLabel(label.clone())))
        })
        .when(target, |d| {
            d.drag_over::<ExplorerKey>(move |s, _, _, _| s.bg(wash))
                .on_drop(move |dragged: &ExplorerKey, window, cx| {
                    let dragged = *dragged;
                    on_workbench(&drop, window, cx, |w, _, cx| w.drop_on(dragged, key, cx));
                })
        })
        .context_menu(move |menu, _, cx| row_menu(menu, key, &menu_wb, cx))
}

impl Render for ExplorerPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = if cx.theme().is_dark() {
            &self.dark
        } else {
            &self.light
        };
        let rows = cx.processor(|p, ix: usize, _, cx| {
            let row = v_flex().w_full();
            match p.rows.get(ix) {
                Some(r) => row.child(p.line(ix, r, cx)),
                None => row.children(p.base_folder(cx)),
            }
            .into_any_element()
        });
        let wb = self.workbench.clone();
        let filter_entity = self.filter.clone();
        let tree = div()
            .id("explorer")
            .role(Role::Tree)
            .aria_label(word("workbench-explorer", cx))
            .key_context("Explorer")
            .holds_keyboard(&self.focus_handle)
            .flex_1()
            .min_h_0()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|p, _, window, cx| window.focus(&p.focus_handle, cx)),
            )
            .on_key_down(move |ev, window, cx| {
                if ev.keystroke.key == "escape" {
                    let has_filter = !filter_entity.read(cx).value().is_empty();
                    on_workbench(&wb, window, cx, move |w, window, cx| {
                        if has_filter {
                            w.clear_explorer_filter(window, cx);
                        } else {
                            w.let_go(cx);
                        }
                    });
                }
            })
            .child(list(self.list.clone(), rows).size_full().py_1());
        let is_dark = cx.theme().is_dark();
        let muted = color(&t.ink_muted);
        let hover_util = color(&t.raised);
        let line_color = color(&t.line);
        let has_filter = !self.filter.read(cx).value().is_empty();
        let util_btn = |id: &'static str, name: &str, icon_el: Icon| {
            let name = SharedString::from(word(name, cx));
            div()
                .id(id)
                .pressable()
                .aria_label(name.clone())
                .tooltip(move |window, cx| {
                    gpui_component::tooltip::Tooltip::new(name.clone()).build(window, cx)
                })
                .p_1()
                .rounded_sm()
                .cursor_pointer()
                .text_color(muted)
                .hover(move |s| s.bg(hover_util))
                .child(icon_el.xsmall())
        };
        let (wb_expand, wb_collapse, wb_filter) = (
            self.workbench.clone(),
            self.workbench.clone(),
            self.workbench.clone(),
        );
        let utility_strip = h_flex()
            .px_2()
            .py_0p5()
            .gap_1()
            .items_center()
            .child(
                util_btn(
                    "explorer-expand-all",
                    "explorer-expand-all",
                    lucide_icon("chevrons-up-down"),
                )
                .pressable()
                .on_click(move |_, window, cx| {
                    on_workbench(&wb_expand, window, cx, |w, _, cx| {
                        w.expand_all_explorer(cx);
                    });
                }),
            )
            .child(
                util_btn(
                    "explorer-collapse-all",
                    "explorer-collapse-all",
                    lucide_icon("chevrons-down-up"),
                )
                .pressable()
                .on_click(move |_, window, cx| {
                    on_workbench(&wb_collapse, window, cx, |w, _, cx| {
                        w.collapse_all_explorer(cx);
                    });
                }),
            )
            .child(div().flex_1())
            .child(
                util_btn(
                    "explorer-filter-toggle",
                    if has_filter {
                        "grid-clear-filters"
                    } else {
                        "cmd-filter-explorer"
                    },
                    if has_filter {
                        Icon::new(IconName::Close)
                    } else {
                        Icon::new(IconName::Search)
                    },
                )
                .pressable()
                .on_click(move |_, window, cx| {
                    on_workbench(&wb_filter, window, cx, move |w, window, cx| {
                        if has_filter {
                            w.clear_explorer_filter(window, cx);
                        } else {
                            w.focus_explorer_filter(window, cx);
                        }
                    });
                }),
            );
        let (wb_theme, wb_keys, wb_palette) = (
            self.workbench.clone(),
            self.workbench.clone(),
            self.workbench.clone(),
        );
        let footer_bar = h_flex()
            .px_2()
            .py_1()
            .gap_1()
            .items_center()
            .border_t_1()
            .border_color(line_color)
            .child(
                util_btn(
                    "explorer-footer-palette",
                    "cmd-palette",
                    lucide_icon("search"),
                )
                .pressable()
                .on_click(move |_, window, cx| {
                    on_workbench(&wb_palette, window, cx, |w, window, cx| {
                        w.run("palette", window, cx);
                    });
                }),
            )
            .child(
                util_btn(
                    "explorer-footer-shortcuts",
                    "cmd-show-shortcuts",
                    lucide_icon("keyboard"),
                )
                .pressable()
                .on_click(move |_, window, cx| {
                    on_workbench(&wb_keys, window, cx, |w, window, cx| {
                        w.run("show-shortcuts", window, cx);
                    });
                }),
            )
            .child(div().flex_1())
            .child(
                util_btn(
                    "explorer-footer-theme",
                    "cmd-toggle-theme",
                    lucide_icon(if is_dark { "sun" } else { "moon" }),
                )
                .pressable()
                .on_click(move |_, window, cx| {
                    on_workbench(&wb_theme, window, cx, |w, window, cx| {
                        w.run("toggle-theme", window, cx);
                    });
                }),
            );
        let mode_btn = |id: &'static str, label: String, target: ExplorerMode| {
            let active = self.mode == target;
            let wb = self.workbench.clone();
            let accent = color(&t.accent);
            let surface = color(&t.surface);
            let ink = color(&t.ink);
            div()
                .id(id)
                .flex_1()
                .py_0p5()
                .text_center()
                .text_xs()
                .cursor_pointer()
                .when(active, |d| {
                    d.bg(accent).text_color(gpui::white()).font_semibold()
                })
                .when(!active, |d| d.bg(surface).text_color(ink))
                .pressable()
                .aria_toggled(active.into())
                .on_click(move |_, window, cx| {
                    on_workbench(&wb, window, cx, |w, _, cx| w.set_explorer_mode(target, cx));
                })
                .child(said(label))
        };
        let mode_bar = h_flex()
            .mx_1()
            .mt_1()
            .rounded_md()
            .overflow_hidden()
            .border_1()
            .border_color(color(&t.line_strong))
            .child(mode_btn(
                "explorer-mode-project",
                word("explorer-mode-project", cx),
                ExplorerMode::Project,
            ))
            .child(mode_btn(
                "explorer-mode-tara",
                word("explorer-mode-tara", cx),
                ExplorerMode::TaraSteps,
            ));
        div()
            .size_full()
            .flex()
            .flex_col()
            .text_sm()
            .bg(cx.theme().sidebar)
            .text_color(cx.theme().sidebar_foreground)
            .child(mode_bar)
            .child(div().px_1().pt_1().child(Input::new(&self.filter).small()))
            .child(utility_strip)
            .child(tree)
            .child(footer_bar)
    }
}

/// One group of the shortcut list: its name and, per command, icon, label
/// and shortcut keystroke.
pub type ShortcutGroup = (
    SharedString,
    Vec<(IconName, SharedString, Option<Keystroke>)>,
);

/// The shortcut list tab: every command with its keys, by group.
pub struct ShortcutsTab {
    pub focus_handle: FocusHandle,
    pub title: SharedString,
    pub groups: Vec<ShortcutGroup>,
}

dock_panel!(ShortcutsTab, "ShortcutsTab");

impl Render for ShortcutsTab {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let groups = self.groups.iter().map(|(name, rows)| {
            let rows = rows.iter().map(|(icon, label, keys)| {
                let row = div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(Icon::new(icon.clone()).small())
                    .child(div().flex_1().child(said(label.clone())));
                match keys {
                    Some(k) => row.child(Kbd::new(k.clone())),
                    None => row,
                }
            });
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(
                    div()
                        .text_color(theme.muted_foreground)
                        .child(said(name.clone())),
                )
                .children(rows)
        });
        div()
            .id("shortcuts")
            .size_full()
            .overflow_y_scroll()
            .p_3()
            .flex()
            .flex_col()
            .gap_3()
            .text_sm()
            .text_color(theme.foreground)
            .children(groups)
    }
}

/// Defines a panel of a few lines of text: the Overview tab, the inspector
/// and the bottom dock of the skeleton.
macro_rules! text_panel {
    ($(#[$doc:meta])* $ty:ident) => {
        $(#[$doc])*
        pub struct $ty {
            focus_handle: FocusHandle,
            title: SharedString,
            heading: Option<SharedString>,
            lines: Vec<SharedString>,
        }

        impl $ty {
            pub fn new(
                title: SharedString,
                heading: Option<SharedString>,
                lines: Vec<SharedString>,
                cx: &mut Context<Self>,
            ) -> Self {
                let focus_handle = cx.focus_handle();
                Self { focus_handle, title, heading, lines }
            }

            /// Replaces the title, heading and lines.
            #[allow(dead_code)] // only the list and element tabs change
            pub fn set(
                &mut self,
                title: SharedString,
                heading: Option<SharedString>,
                lines: Vec<SharedString>,
                cx: &mut Context<Self>,
            ) {
                (self.title, self.heading, self.lines) = (title, heading, lines);
                cx.notify();
            }
        }

        dock_panel!($ty, stringify!($ty));

        impl Render for $ty {
            fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
                text_body(self.heading.clone(), &self.lines, cx)
            }
        }
    };
}

text_panel!(
    /// A folder's elements, or every problem, one line each (read-only).
    ListTab
);
text_panel!(
    /// One element: visual ID, name and kind (read-only).
    ElementTab
);

fn text_body(heading: Option<SharedString>, lines: &[SharedString], cx: &gpui::App) -> gpui::Div {
    let theme = cx.theme();
    let heading = heading.map(|h| div().text_lg().text_color(theme.foreground).child(said(h)));
    div()
        .size_full()
        .p_3()
        .flex()
        .flex_col()
        .gap_1()
        .text_sm()
        .text_color(theme.muted_foreground)
        .children(heading)
        .children(lines.iter().map(|l| div().child(said(l.clone()))))
}
