//! Hosted company catalog and explicit draft review in the existing drawer.

use std::collections::BTreeMap;
use std::sync::Arc;

use aegis_client::commands::Command;
use aegis_client::company_library::{
    CompanySuggestion, draft_item, filled_company_pack, rank_suggestions, selection_facets,
};
use aegis_client::library::{fragment_library_item, is_origin_note};
use aegis_client::phrase::Explain as _;
use aegis_client::state::{CompanyLibraryLoad as Load, CompanyLibraryView, ProjectView};
use aegis_client::workspace::Replica;
use aegis_model::library::{Facet, ItemKind, LibraryItem, company};
use aegis_model::{ElementRef, TreeRole};
use aegis_server::pb::{CompanyLibraryState as State, CompanyLibrarySummary as Row};
use gpui::{AnyElement, ClickEvent};
use gpui_component::input::{Textarea, TextareaState};

use super::super::widgets::said;
use super::*;

#[derive(Default)]
pub(super) struct CompanyDrawer {
    pub(super) showing: bool,
    context: Option<(String, u64)>,
    revision: u64,
    handled: u64,
    project: Option<Arc<Replica>>,
    view: CompanyLibraryView,
    picked: Option<String>,
    previous_pack: Option<Arc<LibraryPack>>,
    slots: BTreeMap<String, Entity<InputState>>,
    suggestions: Vec<CompanySuggestion>,
    selection: Option<NodeId>,
    seen_offer: u64,
    offer: bool,
    draft: Option<Draft>,
    fragment_save: Option<bool>,
    write: Option<PendingCompanyWrite>,
    feedback: Option<String>,
}

struct PendingCompanyWrite {
    save: bool,
    sent_after: u64,
    baseline: Option<Result<Row, String>>,
}

const FACETS: [(Facet, &str); 3] = [
    (Facet::Interface, "company-interface"),
    (Facet::Asset, "company-asset"),
    (Facet::Attack, "company-attack"),
];

struct Draft {
    item: LibraryItem,
    name: Entity<InputState>,
    root: Entity<InputState>,
    tags: [Entity<InputState>; 3],
    attribution: Entity<TextareaState>,
    origins: String,
    confirmed: bool,
    _label_change: Subscription,
}

impl Draft {
    fn item(&self, cx: &gpui::App) -> LibraryItem {
        let mut item = self.item.clone();
        item.name = self.name.read(cx).value().trim().to_owned();
        item.tree.label = self.root.read(cx).value().trim().to_owned();
        if item.tree.label.contains("{{") {
            item.kind = ItemKind::Template;
        }
        for ((facet, _), input) in FACETS.iter().zip(&self.tags) {
            let text = input.read(cx).value();
            let values: Vec<_> = text
                .split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .collect();
            if values.is_empty() {
                item.facets.remove(facet);
            } else {
                item.facets.insert(*facet, values);
            }
        }
        item
    }
}

fn same_list(left: &CompanyLibraryView, right: &CompanyLibraryView) -> bool {
    match (&left.list, &right.list) {
        (Load::Ready(a), Load::Ready(b)) => Arc::ptr_eq(a, b),
        (Load::Failed(a), Load::Failed(b)) => a == b,
        (Load::Idle, Load::Idle) | (Load::Loading, Load::Loading) => true,
        _ => false,
    }
}

impl CompanyDrawer {
    fn rows(&self) -> &[Row] {
        match &self.view.list {
            Load::Ready(rows) => rows,
            _ => &[],
        }
    }

    fn row(&self) -> Option<&Row> {
        let id = self.picked.as_ref()?;
        self.rows().iter().find(|row| &row.item_id == id)
    }

    fn item(&self) -> Option<&Load<Arc<LibraryPack>>> {
        let (id, load) = self.view.item.as_ref()?;
        (self.picked.as_ref() == Some(id)).then_some(load)
    }

    fn pack(&self) -> Option<&LibraryPack> {
        match self.item()? {
            Load::Ready(pack)
                if self
                    .previous_pack
                    .as_ref()
                    .is_none_or(|old| !Arc::ptr_eq(pack, old)) =>
            {
                Some(pack)
            }
            _ => None,
        }
    }

    fn rank(&mut self, tree: TreeId) {
        self.suggestions = self.project.as_ref().map_or_else(Vec::new, |p| {
            let facets = selection_facets(&p.project, tree, self.selection);
            rank_suggestions(self.rows(), &facets)
        });
    }
}

impl TreeTab {
    pub(in crate::app) fn sync_company(
        &mut self,
        p: &ProjectView,
        revision: u64,
        handled: u64,
        active: bool,
        cx: &mut Context<Self>,
    ) -> bool {
        let state = &mut self.company;
        if !active {
            let changed = state.context.is_some();
            if changed {
                *state = CompanyDrawer::default();
            }
            state.seen_offer = p.company_library_offer.map_or(0, |offer| offer.token);
            if changed {
                cx.notify();
            }
            return changed;
        }
        let context = (p.entry.id.clone(), p.review_epoch);
        if state.context.as_ref() != Some(&context) {
            let seen_offer = state.seen_offer;
            *state = CompanyDrawer {
                context: Some(context),
                seen_offer,
                ..Default::default()
            };
        } else if revision == state.revision {
            return false;
        }
        state.revision = revision;
        state.handled = handled;
        let rank = !same_list(&state.view, &p.company_library)
            || state
                .project
                .as_ref()
                .is_none_or(|old| !Arc::ptr_eq(old, &p.current));
        state.project = Some(p.current.clone());
        state.view = p.company_library.clone();
        if let Some(PendingCompanyWrite {
            save,
            sent_after,
            baseline,
        }) = &mut state.write
        {
            if state.view.writing {
                *baseline = None;
            } else if let Some(result) = &state.view.write_result
                && (state.view.write_result != *baseline
                    || (result.is_err() && handled > *sent_after))
            {
                state.feedback = Some(match result {
                    Ok(_) if *save => {
                        state.draft = None;
                        self.catalog.tr("company-saved")
                    }
                    Ok(_) => self.catalog.tr("company-updated"),
                    Err(error) => error.clone(),
                });
                state.write = None;
            }
        }
        let previous = state.selection;
        self.company_selection_changed();
        if rank && previous == self.company.selection {
            self.company.rank(self.tree_id);
        }
        if let Some(offer) = p
            .company_library_offer
            .filter(|offer| offer.token > self.company.seen_offer)
        {
            self.company.seen_offer = offer.token;
            self.company.offer = offer.tree == self.tree_id && self.company_can_save();
        }
        cx.notify();
        true
    }

    pub(super) fn company_selection_changed(&mut self) {
        let selected = self
            .selected
            .filter(|node| self.focused_ghost.is_none() && self.position(*node).is_some());
        if selected != self.company.selection {
            self.company.selection = selected;
            self.company.offer = false;
            self.company.draft = None;
            self.company.rank(self.tree_id);
        }
    }

    pub(super) fn dismiss_fragment_save(&mut self) -> bool {
        if self.company.fragment_save.take().is_some() {
            self.company.write = None;
            return true;
        }
        false
    }

    pub(super) fn is_company_open(&self) -> bool {
        self.company.showing
    }

    pub(super) fn company_close(&mut self) {
        self.company.showing = false;
        self.company.picked = None;
        self.company.previous_pack = None;
        self.company.slots.clear();
        self.company.draft = None;
        self.company.offer = false;
        self.company.feedback = None;
        self.company.write = None;
    }

    fn company_send(&mut self, command: Command, cx: &mut Context<Self>) -> bool {
        let sent = self
            .workbench
            .read_with(cx, |w, _| {
                w.hosted
                    .as_ref()
                    .filter(|link| {
                        link.leaving.is_none()
                            && link.session.view().project.as_ref().is_some_and(|p| {
                                self.company.context.as_ref().is_some_and(|(id, epoch)| {
                                    id == &p.entry.id && *epoch == p.review_epoch
                                })
                            })
                    })
                    .is_some_and(|link| link.session.send(command).is_ok())
            })
            .unwrap_or(false);
        if !sent {
            self.company.feedback = Some(self.catalog.tr("company-retry-error"));
        }
        cx.notify();
        sent
    }

    /// Whether the active drawer has a hosted catalog.
    pub fn company_available(&self) -> bool {
        self.company.context.is_some()
    }

    /// Opens the company view and asynchronously refreshes its list.
    pub fn show_company_library(&mut self, cx: &mut Context<Self>) {
        if !self.company_available() {
            return;
        }
        if self.library.is_none() {
            self.toggle_library(cx);
        }
        self.company.showing = true;
        self.company_send(Command::LoadCompanyLibrary, cx);
    }

    /// Ordered suggestions and their matching facet/value pairs.
    pub fn company_suggestions(&self) -> &[CompanySuggestion] {
        &self.company.suggestions
    }

    /// Selects a catalog row and requests its checked preview when approved.
    pub fn company_pick(&mut self, id: String, cx: &mut Context<Self>) {
        self.company.previous_pack = self
            .workbench
            .read_with(cx, |w, _| {
                let view = w.hosted.as_ref()?.session.view();
                match &view.project.as_ref()?.company_library.item {
                    Some((_, Load::Ready(pack))) => Some(pack.clone()),
                    _ => None,
                }
            })
            .ok()
            .flatten();
        self.company.picked = Some(id.clone());
        self.company.slots.clear();
        self.company.feedback = None;
        if self
            .company
            .row()
            .is_some_and(|row| row.state() == State::Approved)
        {
            self.company_send(Command::LoadCompanyLibraryItem { item_id: id }, cx);
        }
        cx.notify();
    }

    /// Slots declared by the currently selected approved item.
    pub fn company_slots(&self) -> Option<Vec<String>> {
        let pack = self.company.pack()?;
        let keys = company::slot_keys(pack.items().first()?).ok()?;
        Some(keys.into_iter().collect())
    }

    /// Server-authorized lifecycle action for the selected row.
    pub fn company_transition(&self) -> Option<State> {
        match self.company.row().filter(|row| row.can_transition)?.state() {
            State::Draft => Some(State::Approved),
            State::Approved => Some(State::Deprecated),
            _ => None,
        }
    }

    fn company_write(&mut self, command: Command, save: bool, cx: &mut Context<Self>) -> bool {
        if self.company.write.is_some() || self.company.view.writing {
            return false;
        }
        self.company.feedback = None;
        if self.company_send(command, cx) {
            self.company.write = Some(PendingCompanyWrite {
                save,
                sent_after: self.company.handled,
                baseline: self.company.view.write_result.clone(),
            });
            return true;
        }
        false
    }

    /// Applies the eligible lifecycle transition to the selected item.
    pub fn transition_company_item(&mut self, cx: &mut Context<Self>) -> bool {
        let Some((item_id, state)) = self.company.picked.clone().zip(self.company_transition())
        else {
            return false;
        };
        self.company_write(
            Command::SetCompanyLibraryState { item_id, state },
            false,
            cx,
        )
    }

    fn company_mode(&self) -> Option<InsertMode> {
        if !self.can_edit_nodes()
            || !self.company.view.can_insert
            || self.company.row()?.state() != State::Approved
        {
            return None;
        }
        let project = &self.company.project.as_ref()?.project;
        let tree = self.tree_id;
        let idx = project.attack_tree_idx(&tree)?;
        let t = project.attack_tree(idx)?;
        let node = self.selected?;
        let at = t.idx_of(&node)?;
        if t.get(at)?.gate_kind().is_some() {
            Some(InsertMode::UnderGate { tree, gate: node })
        } else if t.parents(at).count() == 1
            && project.step_shared(idx, at).is_none()
            && project.step_fragment(idx, at).is_none()
        {
            Some(InsertMode::InPlaceOfLeaf { tree, leaf: node })
        } else {
            None
        }
    }

    /// Validates the current preview and bindings before sending one hosted insert.
    pub fn insert_company_item(
        &mut self,
        slots: BTreeMap<String, String>,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some((mode, pack)) = self.company_mode().zip(self.company.pack()) else {
            return false;
        };
        if let Err(error) = filled_company_pack(pack, &slots) {
            self.company.feedback = Some(error.text_in(&self.catalog));
            cx.notify();
            return false;
        }
        let Some(item_id) = self.company.picked.clone() else {
            return false;
        };
        self.company.feedback = None;
        let options = InsertOptions {
            with_ratings: self.library_ratings,
            language: self.catalog.language(),
            ..Default::default()
        };
        self.company_send(
            Command::InsertCompanyLibrary {
                item_id,
                mode,
                options,
                slots,
            },
            cx,
        )
    }

    fn company_can_save(&self) -> bool {
        self.company_available() && self.can_edit_nodes() && self.company.selection.is_some()
    }

    /// Whether a fresh confirmed edit offers to save this selection.
    pub fn company_save_offered(&self) -> bool {
        self.company.offer && self.company_can_save()
    }

    /// Dismisses the current offer for this selection.
    pub fn dismiss_company_offer(&mut self, cx: &mut Context<Self>) {
        self.company.offer = false;
        cx.notify();
    }

    /// Captures a portable draft for review without making a server write.
    pub fn review_company_draft(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.company_can_save() || self.company.write.is_some() || self.company.view.writing {
            return;
        }
        if !self.company.showing {
            self.show_company_library(cx);
        }
        self.company.offer = false;
        self.company.feedback = None;
        let Some(project) = self.company.project.as_ref().map(|p| &p.project) else {
            return;
        };
        let item = match draft_item(project, self.tree_id, self.company.selection) {
            Ok(item) => item,
            Err(error) => {
                self.company.feedback = Some(error.text_in(&self.catalog));
                return;
            }
        };
        let origins = project
            .description(ElementRef::Tree(self.tree_id))
            .unwrap_or_default()
            .lines()
            .filter(|line| is_origin_note(line))
            .collect::<Vec<_>>()
            .join("\n");
        let mut input =
            |value: String| cx.new(|cx| InputState::new(window, cx).default_value(value));
        let name = input(item.name.clone());
        let root = input(item.tree.label.clone());
        let tags = FACETS.map(|(facet, _)| {
            input(
                item.facets
                    .get(&facet)
                    .map_or_else(String::new, |v| v.join(", ")),
            )
        });
        let attribution = cx.new(|cx| TextareaState::new(window, cx).auto_grow(2, 5));
        let label_change = cx.subscribe(&root, |_, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        });
        self.company.draft = Some(Draft {
            item,
            name,
            root,
            tags,
            attribution,
            origins,
            confirmed: false,
            _label_change: label_change,
        });
        cx.notify();
    }

    /// Input for the root label of the draft under review.
    pub fn company_draft_root(&self) -> Option<&Entity<InputState>> {
        self.company.draft.as_ref().map(|draft| &draft.root)
    }

    /// Records the analyst's internal-sharing confirmation for the open form.
    pub fn confirm_company_sharing(&mut self, confirm: bool, cx: &mut Context<Self>) {
        if let Some(draft) = &mut self.company.draft {
            draft.confirmed = confirm;
            cx.notify();
        }
    }

    /// Submits the reviewed draft, retaining the form on refusal.
    pub fn submit_company_draft(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(draft) = self
            .company
            .draft
            .as_ref()
            .filter(|d| d.confirmed && self.company_can_save())
        else {
            return false;
        };
        let item = draft.item(cx);
        let attribution = draft.attribution.read(cx).value();
        let sources = [draft.origins.as_str(), attribution.trim()]
            .into_iter()
            .filter(|line| !line.is_empty())
            .collect::<Vec<_>>()
            .join("\n");
        if let Err(error) = company::make_pack(&self.tree_id.to_string(), item.clone(), &sources) {
            self.company.feedback = Some(error.text_in(&self.catalog));
            cx.notify();
            return false;
        }
        self.company_write(
            Command::SaveCompanyLibraryDraft {
                item: Box::new(item),
                sources,
                confirm_internal_sharing: true,
            },
            true,
            cx,
        )
    }

    /// Whether this tab shows a live shared fragment with an authorized company
    /// library destination (144b).
    #[must_use]
    pub fn can_save_fragment_to_library(&self) -> bool {
        self.company_available()
            && self.can_edit_nodes()
            && self.company.project.as_ref().is_some_and(|replica| {
                replica
                    .project
                    .attack_tree_idx(&self.tree_id)
                    .and_then(|idx| replica.project.attack_tree_role(idx))
                    == Some(TreeRole::Fragment)
            })
    }

    /// Opens the inline "Save fragment to library" confirmation bar (144b).
    pub fn open_save_fragment_prompt(&mut self, cx: &mut Context<Self>) {
        if !self.can_save_fragment_to_library()
            || self.company.write.is_some()
            || self.company.view.writing
        {
            return;
        }
        self.company.feedback = None;
        self.company.fragment_save = Some(false);
        cx.notify();
    }

    /// Sets whether the pending fragment save includes direct feasibility ratings.
    pub fn set_save_fragment_ratings(&mut self, with_ratings: bool, cx: &mut Context<Self>) {
        if self.company.fragment_save.is_some() {
            self.company.fragment_save = Some(with_ratings);
            cx.notify();
        }
    }

    /// Cancels the pending fragment save without writing to the server.
    pub fn cancel_save_fragment(&mut self, cx: &mut Context<Self>) {
        if self.company.fragment_save.take().is_some() {
            cx.notify();
        }
    }

    /// Confirms saving the live fragment as a company library draft (144b).
    pub fn confirm_save_fragment(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(with_ratings) = self.company.fragment_save else {
            return false;
        };
        if !self.can_save_fragment_to_library()
            || self.company.write.is_some()
            || self.company.view.writing
        {
            return false;
        }
        let Some(project) = self.company.project.as_ref().map(|p| &p.project) else {
            return false;
        };
        let item_id = format!("frag-{}", TreeId::new_v7());
        let item = match fragment_library_item(project, self.tree_id, item_id, with_ratings) {
            Ok(item) => item,
            Err(error) => {
                self.company.feedback = Some(error.text_in(&self.catalog));
                cx.notify();
                return false;
            }
        };
        if let Err(error) = company::make_pack(&self.tree_id.to_string(), item.clone(), "") {
            self.company.feedback = Some(error.text_in(&self.catalog));
            cx.notify();
            return false;
        }
        self.company.fragment_save = None;
        if !self.company.showing {
            self.show_company_library(cx);
        }
        self.company_write(
            Command::SaveCompanyLibraryDraft {
                item: Box::new(item),
                sources: String::new(),
                confirm_internal_sharing: true,
            },
            true,
            cx,
        )
    }

    pub(super) fn fragment_save_button(&self, cx: &Context<Self>) -> Option<AnyElement> {
        self.can_save_fragment_to_library().then(|| {
            self.company_button(
                "tree-save-fragment-to-library",
                self.company.write.is_none() && !self.company.view.writing,
                |this, _, cx| this.open_save_fragment_prompt(cx),
                cx,
            )
        })
    }

    pub(super) fn fragment_save_bar(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let with_ratings = self.company.fragment_save?;
        let t = self.tokens(cx);
        let can_submit = self.can_save_fragment_to_library()
            && self.company.write.is_none()
            && !self.company.view.writing;
        Some(
            div()
                .id("tree-save-fragment-bar")
                .w_full()
                .px_3()
                .py_2()
                .bg(color(&t.raised))
                .border_b_1()
                .border_color(color(&t.line))
                .flex()
                .flex_col()
                .gap_1p5()
                .child(div().text_xs().font_semibold().child(said(format!(
                    "{} · {}",
                    self.catalog.tr("company-catalog"),
                    self.title
                ))))
                .child(
                    div()
                        .text_xs()
                        .text_color(color(&t.ink_muted))
                        .child(said(self.catalog.tr("tree-save-fragment-scope"))),
                )
                .child(
                    h_flex()
                        .gap_2()
                        .items_center()
                        .child(
                            div()
                                .id("tree-save-fragment-ratings")
                                .cursor_pointer()
                                .text_xs()
                                .pressable()
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.set_save_fragment_ratings(!with_ratings, cx);
                                }))
                                .child(said(format!(
                                    "[{}] {}",
                                    if with_ratings { "x" } else { " " },
                                    self.catalog.tr("tree-save-fragment-ratings")
                                ))),
                        )
                        .child(self.company_button(
                            "tree-save-fragment-confirm",
                            can_submit,
                            |this, _, cx| {
                                this.confirm_save_fragment(cx);
                            },
                            cx,
                        ))
                        .child(self.company_button(
                            "tree-save-fragment-cancel",
                            true,
                            |this, _, cx| this.cancel_save_fragment(cx),
                            cx,
                        )),
                )
                .into_any_element(),
        )
    }

    fn company_button(
        &self,
        key: &'static str,
        enabled: bool,
        action: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
        cx: &Context<Self>,
    ) -> AnyElement {
        let t = self.tokens(cx);
        styled_chip(color(&t.surface), color(&t.line))
            .id(key)
            .child(said(self.catalog.tr(key)))
            .when(enabled, |d| {
                d.cursor_pointer().pressable().on_click(
                    cx.listener(move |this, _: &ClickEvent, window, cx| action(this, window, cx)),
                )
            })
            .when(!enabled, |d| d.text_color(color(&t.ink_muted)))
            .into_any_element()
    }

    pub(super) fn company_switch(&self, cx: &Context<Self>) -> Option<AnyElement> {
        self.company_available().then(|| {
            self.company_button(
                "company-catalog",
                true,
                |this, _, cx| this.show_company_library(cx),
                cx,
            )
        })
    }

    pub(super) fn company_offer_controls(&self, cx: &Context<Self>) -> Option<AnyElement> {
        self.company_save_offered().then(|| {
            h_flex()
                .gap_1()
                .child(self.company_button("company-save", true, Self::review_company_draft, cx))
                .child(self.company_button(
                    "company-dismiss",
                    true,
                    |this, _, cx| this.dismiss_company_offer(cx),
                    cx,
                ))
                .into_any_element()
        })
    }

    pub(super) fn company_panel(
        &mut self,
        t: &Tokens,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if !self.company.showing {
            return None;
        }
        if self.company.slots.is_empty()
            && let Some(keys) = self.company_slots()
        {
            self.company.slots = keys
                .into_iter()
                .map(|key| (key, cx.new(|cx| InputState::new(window, cx))))
                .collect();
        }
        let button = |key, enabled, action: fn(&mut Self, &mut Window, &mut Context<Self>)| {
            self.company_button(key, enabled, action, cx)
        };
        let row = |section: &str, id: &str, title: String| {
            let item_id = id.to_owned();
            div()
                .id(SharedString::from(format!("company-{section}-{id}")))
                .cursor_pointer()
                .when(self.company.picked.as_deref() == Some(id), |d| {
                    d.bg(color(&t.accent_wash))
                })
                .child(said(title))
                .pressable()
                .on_click(cx.listener(move |this, _, _, cx| this.company_pick(item_id.clone(), cx)))
        };
        let busy = self.company.write.is_some() || self.company.view.writing;
        let mut panel = div()
            .id("company-drawer")
            .w(px(300.))
            .h_full()
            .flex_shrink_0()
            .flex()
            .flex_col()
            .gap_1()
            .p_2()
            .overflow_y_scroll()
            .bg(color(&t.raised))
            .text_color(color(&t.ink))
            .text_xs()
            .child(
                h_flex()
                    .gap_1()
                    .flex_wrap()
                    .child(button("company-built-in", true, |this, _, cx| {
                        this.company_close();
                        cx.notify();
                    }))
                    .child(button("company-refresh", true, |this, _, cx| {
                        this.show_company_library(cx)
                    }))
                    .child(button(
                        "company-save",
                        self.company_can_save() && !busy,
                        Self::review_company_draft,
                    )),
            );
        match &self.company.view.list {
            Load::Loading => panel = panel.child(said(self.catalog.tr("company-loading"))),
            Load::Failed(error) => panel = panel.child(said(error.clone())),
            _ => {}
        }
        if !self.company.suggestions.is_empty() {
            panel = panel.child(
                div()
                    .font_semibold()
                    .child(said(self.catalog.tr("company-suggestions"))),
            );
            for suggestion in &self.company.suggestions {
                let pairs = suggestion
                    .matches
                    .iter()
                    .map(|(facet, value)| {
                        let key = match facet {
                            Facet::Stride => "company-stride",
                            Facet::Interface => FACETS[0].1,
                            Facet::Asset => FACETS[1].1,
                            Facet::Attack => FACETS[2].1,
                            Facet::Catalog => "company-catalog",
                        };
                        format!("{}: {value}", self.catalog.tr(key))
                    })
                    .collect::<Vec<_>>()
                    .join(", ");
                panel = panel.child(
                    row("suggestion", &suggestion.item_id, suggestion.name.clone()).child(
                        div().child(said(
                            self.catalog.tr_with("company-why", &[("matches", &pairs)]),
                        )),
                    ),
                );
            }
        }
        for entry in self.company.rows() {
            let status = self.catalog.tr(match entry.state() {
                State::Draft => "company-draft",
                State::Approved => "company-approved",
                State::Deprecated => "company-deprecated",
                State::Unspecified => "company-unknown",
            });
            let uses = entry.uses.to_string();
            panel = panel.child(row(
                "row",
                &entry.item_id,
                self.catalog.tr_with(
                    "company-row",
                    &[("name", &entry.name), ("status", &status), ("uses", &uses)],
                ),
            ));
        }
        if let Some(next) = self.company_transition() {
            panel = panel.child(button(
                if next == State::Approved {
                    "company-approve"
                } else {
                    "company-deprecate"
                },
                !busy,
                |this, _, cx| {
                    this.transition_company_item(cx);
                },
            ));
        }
        if let Some(entry) = self.company.row().filter(|r| r.state() == State::Approved) {
            match self.company.item() {
                Some(Load::Failed(error)) => {
                    let id = entry.item_id.clone();
                    panel = panel.child(said(error.clone())).child(self.company_button(
                        "company-retry-preview",
                        true,
                        move |this, _, cx| this.company_pick(id.clone(), cx),
                        cx,
                    ));
                }
                _ if self.company.pack().is_some() => {
                    if let Some(item) = self.company.pack().and_then(|p| p.items().first()) {
                        panel = panel.child(div().child(preview(&item.tree, 0)));
                    }
                    for (key, input) in &self.company.slots {
                        panel =
                            panel.child(div().child(said(key.clone())).child(Input::new(input)));
                    }
                    panel = panel
                        .child(button(
                            if self.library_ratings {
                                "company-ratings-on"
                            } else {
                                "company-ratings"
                            },
                            true,
                            |this, _, cx| this.library_set_ratings(!this.library_ratings, cx),
                        ))
                        .child(button(
                            "company-insert",
                            self.company_mode().is_some(),
                            |this, _, cx| {
                                let slots = this
                                    .company
                                    .slots
                                    .iter()
                                    .map(|(key, input)| {
                                        (key.clone(), input.read(cx).value().to_string())
                                    })
                                    .collect();
                                this.insert_company_item(slots, cx);
                            },
                        ));
                }
                _ => panel = panel.child(said(self.catalog.tr("company-loading"))),
            }
        }
        if let Some(draft) = &self.company.draft {
            let item = draft.item(cx);
            panel = panel
                .child(
                    div()
                        .font_semibold()
                        .child(said(self.catalog.tr("company-review"))),
                )
                .child(said(self.catalog.tr("company-discarded")))
                .child(preview(&item.tree, 0))
                .child(
                    div()
                        .child(said(self.catalog.tr("company-name")))
                        .child(Input::new(&draft.name)),
                )
                .child(
                    div()
                        .child(said(self.catalog.tr("company-root")))
                        .child(Input::new(&draft.root)),
                )
                .child(said(self.catalog.tr("company-template")))
                .child(said(self.catalog.tr("company-tag-hint")));
            match company::slot_keys(&item) {
                Ok(keys) if !keys.is_empty() => {
                    panel = panel.child(said(keys.into_iter().collect::<Vec<_>>().join(", ")))
                }
                Err(error) => panel = panel.child(said(error.text_in(&self.catalog))),
                _ => {}
            }
            for ((_, label), input) in FACETS.iter().zip(&draft.tags) {
                panel = panel.child(
                    div()
                        .child(said(self.catalog.tr(label)))
                        .child(Input::new(input)),
                );
            }
            panel = panel
                .child(
                    div()
                        .child(said(self.catalog.tr("company-attribution")))
                        .child(said(draft.origins.clone()))
                        .child(Textarea::new(&draft.attribution)),
                )
                .child(button(
                    if draft.confirmed {
                        "company-confirmed"
                    } else {
                        "company-confirm"
                    },
                    !busy,
                    |this, _, cx| {
                        let confirm = this
                            .company
                            .draft
                            .as_ref()
                            .is_some_and(|draft| !draft.confirmed);
                        this.confirm_company_sharing(confirm, cx);
                    },
                ))
                .child(button(
                    "company-submit",
                    draft.confirmed && !busy && self.company_can_save(),
                    |this, _, cx| {
                        this.submit_company_draft(cx);
                    },
                ));
        }
        Some(
            panel
                .children(self.company.feedback.clone())
                .into_any_element(),
        )
    }
}

fn preview(node: &aegis_model::library::ItemNode, depth: usize) -> gpui::Div {
    div()
        .pl(px(if depth == 0 { 0. } else { 10. }))
        .child(said(node.label.clone()))
        .children(node.children.iter().map(|child| preview(child, depth + 1)))
}
