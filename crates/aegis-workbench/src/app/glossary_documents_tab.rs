//! Project-wide lists in one dock panel: the glossary and related documents
//! (FND-11, FND-12), the parties and the configuration conditions.

use std::rc::Rc;

use aegis_client::commands::{Edit, ProjectListField};
use aegis_client::i18n::Catalog;
use aegis_client::pages::{ProjectListKind, project_list_rows};
use aegis_client::workspace::Workspace;
use aegis_model::{ElementId, PartyKind};
use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, AppContext as _, Context, Entity, FocusHandle, InteractiveElement as _,
    IntoElement, KeyDownEvent, ParentElement as _, Render, SharedString,
    StatefulInteractiveElement as _, Styled as _, Subscription, WeakEntity, Window, div,
};
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::input::{Input, InputEvent, InputState};
use gpui_component::{
    ActiveTheme as _, Disableable as _, Sizable as _, StyledExt as _, h_flex, v_flex,
};

use super::color;
use super::panels::dock_panel;
use super::widgets::{
    HoldsKeyboard as _, Pressable as _, Segment, breadcrumb_bar, said, segment, segments,
};
use super::workbench::Workbench;
use crate::theme::{Tokens, dark, light};

#[derive(Clone, Copy, PartialEq, Eq)]
enum DraftTarget {
    Add,
    Field(ElementId, ProjectListField),
}

const fn columns(list: ProjectListKind) -> [Option<ProjectListField>; 4] {
    match list {
        ProjectListKind::Glossary => [
            Some(ProjectListField::Name),
            Some(ProjectListField::Description),
            Some(ProjectListField::Japanese),
            None,
        ],
        ProjectListKind::Documents => [
            Some(ProjectListField::Name),
            Some(ProjectListField::DocumentId),
            Some(ProjectListField::Version),
            Some(ProjectListField::Link),
        ],
        ProjectListKind::Parties => [
            Some(ProjectListField::Name),
            Some(ProjectListField::Role),
            None,
            None,
        ],
        ProjectListKind::Conditions => [
            Some(ProjectListField::Name),
            Some(ProjectListField::Present),
            None,
            None,
        ],
    }
}

/// The values a field takes with their message IDs, when it is a choice.
fn choices(field: ProjectListField) -> Vec<(&'static str, String)> {
    match field {
        ProjectListField::Role => PartyKind::ALL
            .map(|k| (k.as_str(), format!("party-{}", k.as_str())))
            .to_vec(),
        ProjectListField::Present => [("true", "yes"), ("false", "no")]
            .map(|(value, word)| (value, word.to_owned()))
            .to_vec(),
        _ => Vec::new(),
    }
}

/// The switch of `list`: its element ID and message ID.
const fn switch_ids(list: ProjectListKind) -> (&'static str, &'static str) {
    match list {
        ProjectListKind::Glossary => ("glossary-documents-tab-glossary", "section-glossary"),
        ProjectListKind::Documents => (
            "glossary-documents-tab-documents",
            "glossary-documents-related",
        ),
        ProjectListKind::Parties => ("glossary-documents-tab-parties", "explorer-parties"),
        ProjectListKind::Conditions => ("glossary-documents-tab-conditions", "conditions"),
    }
}

/// The command that opens `list`, whose label is the tab's title.
const fn title_id(list: ProjectListKind) -> &'static str {
    match list {
        ProjectListKind::Glossary | ProjectListKind::Documents => "cmd-show-glossary-documents",
        ProjectListKind::Parties | ProjectListKind::Conditions => "cmd-show-parties",
    }
}

type Rows = Vec<(ElementId, Vec<String>)>;

/// Dock panel for viewing and editing the project's own lists.
pub struct GlossaryDocumentsTab {
    focus_handle: FocusHandle,
    title: SharedString,
    project_name: SharedString,
    active: ProjectListKind,
    /// The rows of each list, in the order of [`ProjectListKind::ALL`].
    rows: [Rows; 4],
    read_only: bool,
    draft: Option<(DraftTarget, Entity<InputState>, Subscription)>,
    apply_focus: FocusHandle,
    cancel_focus: FocusHandle,
    discarded_input_focus: Option<FocusHandle>,
    catalog: Rc<Catalog>,
    workbench: WeakEntity<Workbench>,
}

dock_panel!(GlossaryDocumentsTab, "GlossaryDocumentsTab");

impl GlossaryDocumentsTab {
    /// Creates the panel from `ws`, showing `active`.
    pub fn new(
        project_name: SharedString,
        ws: &Workspace,
        active: ProjectListKind,
        read_only: bool,
        catalog: Rc<Catalog>,
        workbench: WeakEntity<Workbench>,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            focus_handle: cx.focus_handle(),
            title: catalog.tr(title_id(active)).into(),
            project_name,
            active,
            rows: ProjectListKind::ALL.map(|list| project_list_rows(ws, list)),
            read_only,
            draft: None,
            apply_focus: cx.focus_handle(),
            cancel_focus: cx.focus_handle(),
            discarded_input_focus: None,
            catalog,
            workbench,
        }
    }

    /// Replaces rows after an external workspace revision, preserving the
    /// active tab and invalidating any unapplied draft.
    pub fn refresh(
        &mut self,
        project_name: SharedString,
        ws: &Workspace,
        read_only: bool,
        cx: &mut Context<Self>,
    ) {
        self.load(project_name, ws, read_only);
        self.drop_draft(cx);
        cx.notify();
    }

    /// Updates edit permission without replacing rows.
    pub fn set_read_only(&mut self, read_only: bool, cx: &mut Context<Self>) {
        self.read_only = read_only;
        if read_only {
            self.drop_draft(cx);
        }
        cx.notify();
    }

    /// The currently selected list.
    #[must_use]
    pub fn active(&self) -> ProjectListKind {
        self.active
    }

    /// Rows currently displayed for `list`.
    #[must_use]
    pub fn rows(&self, list: ProjectListKind) -> &[(ElementId, Vec<String>)] {
        &self.rows[list as usize]
    }

    /// Rows currently displayed on the active tab.
    #[must_use]
    pub fn active_rows(&self) -> &[(ElementId, Vec<String>)] {
        self.rows(self.active)
    }

    /// Whether edits are currently disabled.
    #[must_use]
    pub fn read_only(&self) -> bool {
        self.read_only
    }

    /// Whether an inline draft is currently open.
    #[must_use]
    pub fn has_draft(&self) -> bool {
        self.draft.is_some()
    }

    /// Switches to another list, discarding any draft.
    pub fn set_active(&mut self, list: ProjectListKind, cx: &mut Context<Self>) {
        if self.active != list {
            self.active = list;
            self.title = self.catalog.tr(title_id(list)).into();
            self.drop_draft(cx);
            cx.notify();
        }
    }

    /// Switches to `list` unless the list on show has the same title.
    pub fn show_group(&mut self, list: ProjectListKind, cx: &mut Context<Self>) {
        if title_id(self.active) != title_id(list) {
            self.set_active(list, cx);
        }
    }

    /// Opens the inline draft to add a new row to the active list.
    pub fn begin_add(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.open_draft(DraftTarget::Add, String::new(), window, cx)
    }

    /// Opens the inline draft to edit one field of `id` on the active list.
    pub fn begin_edit(
        &mut self,
        id: ElementId,
        field: ProjectListField,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(col) = columns(self.active).iter().position(|f| *f == Some(field)) else {
            return false;
        };
        let Some(val) = self
            .active_rows()
            .iter()
            .find(|(r, _)| *r == id)
            .and_then(|(_, c)| c.get(col))
            .cloned()
        else {
            return false;
        };
        self.open_draft(DraftTarget::Field(id, field), val, window, cx)
    }

    /// Replaces the text in the open inline draft without submitting it.
    pub fn set_draft_text(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((_, input, _)) = &self.draft {
            let v = text.to_owned();
            input.update(cx, |s, cx| s.set_value(v, window, cx));
        }
    }

    /// Submits the open inline draft; keeps it open if the edit is refused.
    pub fn apply_draft(&mut self, cx: &mut Context<Self>) -> bool {
        let Some((target, input, _)) = &self.draft else {
            return false;
        };
        let text = input.read(cx).value().to_string();
        let list = self.active;
        let edit = match *target {
            DraftTarget::Add => Edit::AddProjectListRow {
                list,
                id: ElementId::new_v7(),
                name: text,
            },
            DraftTarget::Field(id, field) => Edit::SetProjectListField {
                list,
                id,
                field,
                text,
            },
        };
        self.submit_and_reload(edit, cx)
    }

    /// Sets a field of `id` that is a choice, such as a party's role.
    pub fn choose(
        &mut self,
        id: ElementId,
        field: ProjectListField,
        value: &str,
        cx: &mut Context<Self>,
    ) -> bool {
        self.submit_and_reload(
            Edit::SetProjectListField {
                list: self.active,
                id,
                field,
                text: value.to_owned(),
            },
            cx,
        )
    }

    /// Discards the open inline draft without mutating the workspace.
    pub fn cancel_draft(&mut self, cx: &mut Context<Self>) {
        if self.drop_draft(cx) {
            cx.notify();
        }
    }

    /// Removes `id` from the active list.
    pub fn remove_row(&mut self, id: ElementId, cx: &mut Context<Self>) -> bool {
        self.submit_and_reload(
            Edit::RemoveProjectListRow {
                list: self.active,
                id,
            },
            cx,
        )
    }

    fn load(&mut self, name: SharedString, ws: &Workspace, read_only: bool) {
        self.project_name = name;
        self.rows = ProjectListKind::ALL.map(|list| project_list_rows(ws, list));
        self.read_only = read_only;
    }

    fn drop_draft(&mut self, cx: &Context<Self>) -> bool {
        let Some((_, input, _)) = self.draft.take() else {
            return false;
        };
        // Keep the handle alive until render can check where focus is now.
        self.discarded_input_focus = Some(gpui::Focusable::focus_handle(&input, cx));
        true
    }

    fn open_draft(
        &mut self,
        target: DraftTarget,
        initial: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.read_only {
            if let Some(wb) = self.workbench.upgrade() {
                wb.update(cx, |w, cx| {
                    w.refuse_read_only(cx);
                });
            }
            return false;
        }
        if self.draft.is_some() {
            return false;
        }
        self.discarded_input_focus = None;
        let input = cx.new(|cx| InputState::new(window, cx).default_value(initial));
        input.update(cx, |s, cx| {
            s.focus(window, cx);
            s.select_all(window, cx);
        });
        let sub = cx.subscribe_in(&input, window, |this, _, ev: &InputEvent, _, cx| {
            if let InputEvent::PressEnter { .. } = ev {
                this.apply_draft(cx);
            }
        });
        self.draft = Some((target, input, sub));
        cx.notify();
        true
    }

    fn submit_and_reload(&mut self, edit: Edit, cx: &mut Context<Self>) -> bool {
        let Some(wb) = self.workbench.upgrade() else {
            return false;
        };
        let me = cx.entity_id();
        if !wb.update(cx, |w, cx| w.apply_edit_skipping(&edit, Some(me), cx)) {
            return false;
        }
        self.drop_draft(cx);
        {
            let w = wb.read(cx);
            let name = SharedString::from(w.project_name().to_owned());
            self.load(name, w.workspace(), w.read_only().is_some());
        }
        cx.notify();
        true
    }

    fn draft_editor(&self, input: &Entity<InputState>, cx: &mut Context<Self>) -> impl IntoElement {
        let apply = Button::new("glossary-documents-apply")
            .track_focus(&self.apply_focus)
            .primary()
            .xsmall()
            .label(self.catalog.tr("grid-apply"))
            .on_click(cx.listener(|this, _, _, cx| {
                this.apply_draft(cx);
            }));
        let cancel = Button::new("glossary-documents-cancel")
            .track_focus(&self.cancel_focus)
            .ghost()
            .xsmall()
            .label(self.catalog.tr("workbench-leave-cancel"))
            .on_click(cx.listener(|this, _, _, cx| this.cancel_draft(cx)));
        h_flex()
            .flex_1()
            .min_w_0()
            .items_center()
            .gap_1()
            .child(div().flex_1().min_w_0().child(Input::new(input).small()))
            .child(
                div()
                    .debug_selector(|| "glossary-documents-apply".into())
                    .child(apply),
            )
            .child(
                div()
                    .debug_selector(|| "glossary-documents-cancel".into())
                    .child(cancel),
            )
    }

    fn render_cell(
        &self,
        cell: (usize, ElementId, Option<ProjectListField>),
        text: String,
        t: &Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (cell_id, row_id, field) = cell;
        if let (Some((t_kind, input, _)), Some(f)) = (&self.draft, field)
            && *t_kind == DraftTarget::Field(row_id, f)
        {
            return self.draft_editor(&input.clone(), cx).into_any_element();
        }
        let options = field.map(choices).unwrap_or_default();
        if let (Some(f), false) = (field, options.is_empty()) {
            let read_only = self.read_only;
            return h_flex()
                .flex_1()
                .min_w_0()
                .child(
                    segments(t).children(options.into_iter().map(|(value, label)| {
                        let state = if text == value {
                            Segment::Current
                        } else {
                            Segment::Other
                        };
                        let id = format!("glossary-documents-choice-{cell_id}-{value}");
                        let selector = id.clone();
                        let choice =
                            segment(SharedString::from(id), self.catalog.tr(&label), state, t)
                                .debug_selector(move || selector);
                        if read_only {
                            return choice;
                        }
                        choice.on_click(cx.listener(move |this, _, _, cx| {
                            this.choose(row_id, f, value, cx);
                        }))
                    })),
                )
                .into_any_element();
        }
        let empty = text.is_empty();
        let fg = if empty || field.is_none() {
            color(&t.ink_muted)
        } else {
            color(&t.ink)
        };
        let value = if empty { "—".to_owned() } else { text };
        let selector = format!("glossary-documents-cell-{cell_id}-{value}");
        let base = div()
            .id(("glossary-documents-cell", cell_id))
            .debug_selector(move || selector)
            .flex_1()
            .min_w_0()
            .text_xs()
            .text_color(fg)
            .child(said(value));
        match (field, self.read_only) {
            (Some(f), false) => base
                .cursor_pointer()
                .pressable()
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.begin_edit(row_id, f, window, cx);
                }))
                .into_any_element(),
            _ => base.into_any_element(),
        }
    }
}

impl Render for GlossaryDocumentsTab {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(input) = self.discarded_input_focus.take()
            && (input.is_focused(window)
                || self.apply_focus.is_focused(window)
                || self.cancel_focus.is_focused(window))
        {
            window.focus(&self.focus_handle, cx);
        }
        let t = if cx.theme().is_dark() {
            dark()
        } else {
            light()
        };
        let (ink, muted, line) = (color(&t.ink), color(&t.ink_muted), color(&t.line));
        let crumbs = [self.project_name.clone(), self.title.clone()];
        let cols = columns(self.active);
        let rows = self.active_rows();
        let adding = self
            .draft
            .as_ref()
            .and_then(|(k, i, _)| (*k == DraftTarget::Add).then(|| i.clone()));
        let row_box = |b| {
            h_flex()
                .w_full()
                .items_center()
                .gap_2()
                .py_1()
                .border_b_1()
                .border_color(b)
        };
        let switch = |kind: ProjectListKind| {
            let (id, key) = switch_ids(kind);
            let b = Button::new(id).small().label(self.catalog.tr(key));
            let b = if self.active == kind {
                b.primary()
            } else {
                b.ghost()
            };
            div()
                .debug_selector(move || id.to_owned())
                .child(b.on_click(cx.listener(move |this, _, _, cx| this.set_active(kind, cx))))
        };
        let add_btn = Button::new("glossary-documents-add")
            .small()
            .ghost()
            .label(self.catalog.tr("cmd-grid-add-row"))
            .disabled(self.read_only)
            .on_click(cx.listener(|this, _, window, cx| {
                this.begin_add(window, cx);
            }));
        let toolbar = h_flex()
            .items_center()
            .justify_between()
            .px_4()
            .py_1p5()
            .child(h_flex().gap_1().children(ProjectListKind::ALL.map(switch)))
            .child(
                div()
                    .debug_selector(|| "glossary-documents-add".into())
                    .child(add_btn),
            );
        let header = row_box(color(&t.line_strong))
            .font_semibold()
            .text_color(muted)
            .children(
                self.active
                    .headers()
                    .iter()
                    .filter(|h| !h.is_empty())
                    .map(|h| {
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_xs()
                            .child(said(self.catalog.tr(h)))
                    }),
            )
            .child(div().w_16().flex_shrink_0());
        let row_els: Vec<_> = rows
            .iter()
            .enumerate()
            .map(|(r, (id, cells))| {
                let row_id = *id;
                let cell_els: Vec<_> = cols
                    .iter()
                    .enumerate()
                    .take(cells.len())
                    .map(|(c, &f)| {
                        self.render_cell(
                            (r * 4 + c, row_id, f),
                            cells.get(c).cloned().unwrap_or_default(),
                            &t,
                            cx,
                        )
                    })
                    .collect();
                let rem = Button::new(("glossary-documents-remove", r))
                    .ghost()
                    .xsmall()
                    .label(self.catalog.tr("item-entry-remove"))
                    .disabled(self.read_only)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.remove_row(row_id, cx);
                    }));
                row_box(line).children(cell_els).child(
                    h_flex().w_16().flex_shrink_0().child(
                        div()
                            .debug_selector(move || format!("glossary-documents-remove-{r}"))
                            .child(rem),
                    ),
                )
            })
            .collect();
        let empty = rows.is_empty() && adding.is_none();

        v_flex()
            .id("glossary-documents-tab")
            .holds_keyboard(&self.focus_handle)
            .capture_key_down(cx.listener(|this, ev: &KeyDownEvent, _, cx| {
                if this.draft.is_some() && ev.keystroke.key == "escape" {
                    this.cancel_draft(cx);
                    cx.stop_propagation();
                }
            }))
            .size_full()
            .bg(color(&t.sidebar))
            .text_color(ink)
            .child(breadcrumb_bar(&crumbs, None, &t))
            .child(toolbar)
            .child(
                div()
                    .id("glossary-documents-body")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px_4()
                    .py_2()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(header)
                    .when_some(adding, |d, input| {
                        d.child(row_box(line).child(self.draft_editor(&input, cx)))
                    })
                    .children(row_els)
                    .when(empty, |d| {
                        d.child(
                            div()
                                .py_3()
                                .text_xs()
                                .text_color(muted)
                                .child(said(self.catalog.tr("workbench-list-empty"))),
                        )
                    }),
            )
    }
}
