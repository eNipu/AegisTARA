//! The drawer that reviews what the app suggests, next to an attack tree and
//! next to the tables of threats and damage scenarios.

use aegis_client::i18n::Catalog;
use aegis_client::state::ConnectionView;
use aegis_client::suggest::{SuggestionAction, SuggestionPlace, suggestion_rows};
use aegis_client::view::{SuggestionRow, TableId};
use aegis_client::workspace::Workspace;
use aegis_model::SuggestionId;
use gpui::prelude::FluentBuilder as _;
use gpui::{
    Context, InteractiveElement as _, ParentElement as _, SharedString, Stateful,
    StatefulInteractiveElement as _, Styled as _, Window, div, px,
};
use gpui_component::{StyledExt as _, h_flex};

use super::color;
use super::table_tab::TableTab;
use super::tree_tab::TreeTab;
use super::widgets::{Pressable as _, said, styled_chip};
use crate::theme::Tokens;

/// The pending suggestions of `place`: their branch and rows.
fn pending(
    ws: &Workspace,
    place: SuggestionPlace,
    words: &Catalog,
) -> (Option<SuggestionId>, Vec<SuggestionRow>) {
    let items = ws.suggestions().into_iter().flat_map(|b| b.items());
    let ids: Vec<_> = items.filter(|i| place.has(i)).map(|i| i.id()).collect();
    let mut rows = suggestion_rows(ws, words);
    rows.retain(|row| ids.contains(&row.id));
    let branch = ws.suggestions().filter(|_| !rows.is_empty());
    (branch.map(aegis_model::SuggestionBranch::id), rows)
}

impl TreeTab {
    pub(super) fn rebuild_suggestions(&mut self, ws: &Workspace) {
        let (current, rows) = pending(ws, SuggestionPlace::Tree(self.tree_id()), &self.catalog);
        if current.is_some() && self.suggestion_branch != current {
            self.library = None;
        }
        self.suggestion_branch = current;
        self.suggestion_rows = rows;
    }

    /// Commits the active rename before requesting or reviewing a proposal.
    pub fn review_suggestion(
        &mut self,
        action: SuggestionAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let workbench = self.workbench.clone();
        if self.read_only
            || !workbench
                .read_with(cx, |w, _| w.read_only().is_none() && !w.hosted_leaving())
                .unwrap_or(false)
            || !self.commit_rename(window, cx)
        {
            return;
        }
        let place = SuggestionPlace::Tree(self.tree_id());
        cx.defer(move |cx| {
            let _ = workbench.update(cx, |w, cx| w.review_suggestions(place, action, cx));
        });
    }

    pub(super) fn suggest_steps_button(
        &self,
        t: &Tokens,
        cx: &Context<Self>,
    ) -> impl gpui::IntoElement {
        styled_chip(color(&t.surface), color(&t.line))
            .id("tree-suggest-steps")
            .debug_selector(|| "tree-suggest-steps".to_owned())
            .child(said(self.catalog.tr("workbench-tree-suggest-steps")))
            .when(self.read_only, |d| d.text_color(color(&t.ink_muted)))
            .when(!self.read_only, |d| {
                d.cursor_pointer()
                    .pressable()
                    .on_click(cx.listener(|this, _, window, cx| {
                        let selected_node = this.selected_node();
                        this.review_suggestion(
                            SuggestionAction::Generate { selected_node },
                            window,
                            cx,
                        );
                    }))
            })
    }

    pub(super) fn suggestion_panel(
        &self,
        t: &Tokens,
        cx: &Context<Self>,
    ) -> Option<Stateful<gpui::Div>> {
        let shown = Drawer {
            branch: self.suggestion_branch?,
            rows: &self.suggestion_rows,
            focused: self.focused_ghost,
            read_only: self.read_only,
            catalog: &self.catalog,
        };
        Some(shown.render(t, cx, Self::review_suggestion))
    }
}

/// The table's own place for suggestions, if it has one.
const fn place_of(table: TableId) -> Option<SuggestionPlace> {
    match table {
        TableId::Threats => Some(SuggestionPlace::Threats),
        TableId::Damage => Some(SuggestionPlace::Damages),
        _ => None,
    }
}

impl TableTab {
    pub(super) fn rebuild_suggestions(&mut self, ws: &Workspace) {
        // ponytail: the ideas are about the whole project, so the table of
        // every system shows all of them.
        (self.suggestion_branch, self.suggestion_rows) = place_of(self.table)
            .map(|place| pending(ws, place, &self.catalog))
            .unwrap_or_default();
    }

    /// Asks for, accepts or rejects suggestions for this table.
    pub fn review_suggestion(
        &mut self,
        action: SuggestionAction,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (Some(place), workbench) = (place_of(self.table), self.workbench.clone()) else {
            return;
        };
        cx.defer(move |cx| {
            let _ = workbench.update(cx, |w, cx| w.review_suggestions(place, action, cx));
        });
    }

    /// The buttons that ask the company's model; there are none without a
    /// server that has the AI features on, since only a model has ideas for a
    /// table.
    pub(super) fn ask_model_buttons(
        &self,
        t: &Tokens,
        cx: &Context<Self>,
    ) -> Vec<Stateful<gpui::Div>> {
        let hosted = self.workbench.upgrade().and_then(|w| {
            let w = w.read(cx);
            let view = w.hosted.as_ref()?.session.view();
            let on = matches!(
                view.connection,
                ConnectionView::Online {
                    ai_enabled: true,
                    ..
                }
            );
            on.then(|| w.read_only().is_some())
        });
        let (Some(_), Some(read_only)) = (place_of(self.table), hosted) else {
            return Vec::new();
        };
        let find = SuggestionAction::Generate {
            selected_node: None,
        };
        [
            ("table-suggest-missed", "workbench-suggest-missed", find),
            (
                "table-suggest-reasons",
                "workbench-suggest-reasons",
                SuggestionAction::Explain,
            ),
        ]
        .into_iter()
        .map(|(id, label, action)| {
            styled_chip(color(&t.surface), color(&t.line))
                .id(id)
                .debug_selector(move || id.to_owned())
                .child(said(self.catalog.tr(label)))
                .when(read_only, |d| d.text_color(color(&t.ink_muted)))
                .when(!read_only, |d| {
                    d.cursor_pointer().pressable().on_click(cx.listener(
                        move |this, _, window, cx| {
                            this.review_suggestion(action, window, cx);
                        },
                    ))
                })
        })
        .collect()
    }

    pub(super) fn suggestion_panel(
        &self,
        t: &Tokens,
        cx: &Context<Self>,
    ) -> Option<Stateful<gpui::Div>> {
        let shown = Drawer {
            branch: self.suggestion_branch?,
            rows: &self.suggestion_rows,
            focused: None,
            read_only: self
                .workbench
                .upgrade()
                .is_none_or(|w| w.read(cx).read_only().is_some()),
            catalog: &self.catalog,
        };
        Some(shown.render(t, cx, Self::review_suggestion))
    }
}

/// What the drawer shows.
struct Drawer<'a> {
    branch: SuggestionId,
    rows: &'a [SuggestionRow],
    focused: Option<SuggestionId>,
    read_only: bool,
    catalog: &'a Catalog,
}

impl Drawer<'_> {
    fn render<V: 'static>(
        &self,
        t: &Tokens,
        cx: &Context<V>,
        review: fn(&mut V, SuggestionAction, &mut Window, &mut Context<V>),
    ) -> Stateful<gpui::Div> {
        use SuggestionAction::{Accept, AcceptAll, Reject, RejectAll};

        let branch = self.branch;
        let button = |id: String, key: &str, action| {
            styled_chip(color(&t.surface), color(&t.line))
                .id(SharedString::from(id.clone()))
                .debug_selector(move || id.clone())
                .child(said(self.catalog.tr(key)))
                .when(self.read_only, |d| d.text_color(color(&t.ink_muted)))
                .when(!self.read_only, |d| {
                    d.cursor_pointer().pressable().on_click(cx.listener(
                        move |this, _, window, cx| {
                            review(this, action, window, cx);
                        },
                    ))
                })
        };
        let rows = self.rows.iter().map(|row| {
            let id = row.id;
            div()
                .id(SharedString::from(format!("tree-suggestion-row-{id}")))
                .border_t_1()
                .border_color(color(&t.line))
                .when(self.focused == Some(id), |d| {
                    d.bg(color(&t.accent_wash))
                        .debug_selector(move || format!("tree-suggestion-selected-{id}"))
                })
                .py_2()
                .child(div().text_sm().child(said(row.label.clone())))
                .child(
                    div()
                        .text_xs()
                        .text_color(color(&t.ink_muted))
                        .child(said(row.detail.clone())),
                )
                .when(!row.reason.is_empty(), |d| {
                    let why = self.catalog.tr("workbench-suggestion-why");
                    d.child(
                        div()
                            .py_1()
                            .text_xs()
                            .child(div().font_semibold().child(said(why)))
                            .child(said(row.reason.clone())),
                    )
                })
                .child(
                    h_flex()
                        .gap_1()
                        .child(button(
                            format!("tree-suggestion-accept-{}", row.id),
                            "workbench-tree-suggestion-accept",
                            Accept(row.id),
                        ))
                        .child(button(
                            format!("tree-suggestion-reject-{}", row.id),
                            "workbench-tree-suggestion-reject",
                            Reject(row.id),
                        )),
                )
        });
        div()
            .id("tree-suggestion-drawer")
            .w(px(300.))
            .h_full()
            .flex_shrink_0()
            .flex()
            .flex_col()
            .gap_1()
            .p_2()
            .bg(color(&t.raised))
            .border_l_1()
            .border_color(color(&t.line))
            .child(
                div()
                    .text_sm()
                    .font_semibold()
                    .child(said(self.catalog.tr("workbench-tree-suggestions"))),
            )
            .child(
                h_flex()
                    .gap_1()
                    .child(button(
                        format!("tree-suggestion-accept-all-{branch}"),
                        "workbench-tree-suggestion-accept-all",
                        AcceptAll(branch),
                    ))
                    .child(button(
                        format!("tree-suggestion-reject-all-{branch}"),
                        "workbench-tree-suggestion-reject-all",
                        RejectAll(branch),
                    )),
            )
            .child(
                div()
                    .id("tree-suggestion-rows")
                    .min_h_0()
                    .flex_1()
                    .overflow_y_scroll()
                    .children(rows),
            )
    }
}
