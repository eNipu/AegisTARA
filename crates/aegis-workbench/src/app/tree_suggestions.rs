use aegis_client::suggest::{TreeSuggestionAction, suggestion_rows};
use aegis_client::workspace::Workspace;
use aegis_model::GhostPreview;
use gpui::prelude::FluentBuilder as _;
use gpui::{
    Context, InteractiveElement as _, ParentElement as _, SharedString, Stateful,
    StatefulInteractiveElement as _, Styled as _, Window, div, px,
};
use gpui_component::{StyledExt as _, h_flex};

use super::color;
use super::tree_tab::TreeTab;
use super::widgets::styled_chip;
use crate::theme::Tokens;

impl TreeTab {
    pub(super) fn rebuild_suggestions(&mut self, ws: &Workspace) {
        let tree = self.tree_id();
        let branch = ws.suggestions();
        let ids = branch
            .into_iter()
            .flat_map(|branch| branch.items())
            .filter(|item| matches!(item.preview(), GhostPreview::TreeNode { tree: target, .. } if *target == tree))
            .map(aegis_model::SuggestionItem::id)
            .collect::<Vec<_>>();
        let current = branch
            .filter(|_| !ids.is_empty())
            .map(aegis_model::SuggestionBranch::id);
        if current.is_some() && self.suggestion_branch != current {
            self.library = None;
        }
        self.suggestion_branch = current;
        self.suggestion_rows = suggestion_rows(ws, &self.catalog)
            .into_iter()
            .filter(|row| ids.contains(&row.id))
            .collect();
    }

    /// Commits the active rename before requesting or reviewing a proposal.
    pub fn review_suggestion(
        &mut self,
        action: TreeSuggestionAction,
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
        let tree = self.tree_id();
        cx.defer(move |cx| {
            let _ = workbench.update(cx, |w, cx| w.review_tree_suggestions(tree, action, cx));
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
            .child(self.catalog.tr("workbench-tree-suggest-steps"))
            .when(self.read_only, |d| d.text_color(color(&t.ink_muted)))
            .when(!self.read_only, |d| {
                d.cursor_pointer()
                    .on_click(cx.listener(|this, _, window, cx| {
                        let selected_node = this.selected_node();
                        this.review_suggestion(
                            TreeSuggestionAction::Generate { selected_node },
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
        use TreeSuggestionAction::{Accept, AcceptAll, Reject, RejectAll};

        let branch = self.suggestion_branch?;
        let button = |id: String, key: &str, action| {
            styled_chip(color(&t.surface), color(&t.line))
                .id(SharedString::from(id.clone()))
                .debug_selector(move || id.clone())
                .child(self.catalog.tr(key))
                .when(self.read_only, |d| d.text_color(color(&t.ink_muted)))
                .when(!self.read_only, |d| {
                    d.cursor_pointer()
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.review_suggestion(action, window, cx);
                        }))
                })
        };
        let rows = self.suggestion_rows.iter().map(|row| {
            let id = row.id;
            div()
                .id(SharedString::from(format!("tree-suggestion-row-{id}")))
                .border_t_1()
                .border_color(color(&t.line))
                .when(self.focused_ghost == Some(id), |d| {
                    d.bg(color(&t.accent_wash))
                        .debug_selector(move || format!("tree-suggestion-selected-{id}"))
                })
                .py_2()
                .child(div().text_sm().child(row.label.clone()))
                .child(
                    div()
                        .text_xs()
                        .text_color(color(&t.ink_muted))
                        .child(format!("{} · {}", row.kind, row.detail)),
                )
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
        Some(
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
                        .child(self.catalog.tr("workbench-tree-suggestions")),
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
                ),
        )
    }
}
