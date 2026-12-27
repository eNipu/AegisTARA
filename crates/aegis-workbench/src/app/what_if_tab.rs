//! What-if tab (`157-what-if`, APL-08): pick assumptions, conditions or control statuses to
//! try, see which risks would change, then apply them as one undo step or
//! discard them. The preview comes from `aegis_client::what_if`; nothing is
//! written until Apply.

use aegis_client::commands::Edit;
use aegis_client::i18n::Catalog;
use aegis_client::view::RiskView;
use aegis_client::what_if::{Choice, Pick, RiskChange};
use aegis_model::ControlStatus;
use gpui::{
    Context, FocusHandle, InteractiveElement as _, IntoElement, ParentElement as _, Render,
    SharedString, StatefulInteractiveElement as _, Styled as _, WeakEntity, Window, div, px,
};
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::{
    ActiveTheme as _, Disableable as _, Sizable as _, StyledExt as _, h_flex, v_flex,
};
use std::rc::Rc;

use super::color;
use super::panels::dock_panel;
use super::widgets::{
    HoldsKeyboard as _, Segment, breadcrumb_bar, columns, pill_box, said, section_heading, segment,
    segments, tone_pill_colors,
};
use super::workbench::Workbench;
use crate::theme::{Tokens, dark, light};

/// What the tab shows for its picks.
#[derive(Clone, Debug)]
pub struct WhatIfView {
    /// What can be changed.
    pub choices: Vec<Choice>,
    /// The picks that still change something.
    pub picks: Vec<Pick>,
    /// The risks the picks would change, or why they cannot be previewed.
    pub changes: Result<Vec<RiskChange>, String>,
    /// Whether the project cannot be edited.
    pub read_only: bool,
}

/// The picker beside the preview.
pub struct WhatIfTab {
    focus_handle: FocusHandle,
    title: SharedString,
    project_name: SharedString,
    view: WhatIfView,
    catalog: Rc<Catalog>,
    workbench: WeakEntity<Workbench>,
    light: Tokens,
    dark: Tokens,
}

dock_panel!(WhatIfTab, "WhatIfTab");

impl WhatIfTab {
    /// Builds the tab showing `view`.
    pub fn new(
        title: SharedString,
        project_name: SharedString,
        view: WhatIfView,
        catalog: Rc<Catalog>,
        workbench: WeakEntity<Workbench>,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            focus_handle: cx.focus_handle(),
            title,
            project_name,
            view,
            catalog,
            workbench,
            light: light(),
            dark: dark(),
        }
    }

    /// Replaces what is shown after the project changed.
    pub fn set_view(
        &mut self,
        project_name: SharedString,
        view: WhatIfView,
        cx: &mut Context<Self>,
    ) {
        self.project_name = project_name;
        self.view = view;
        cx.notify();
    }

    /// What is shown.
    #[must_use]
    pub fn view(&self) -> &WhatIfView {
        &self.view
    }

    fn show(&mut self, picks: &[Pick], cx: &mut Context<Self>) {
        if let Ok(view) = self.workbench.read_with(cx, |w, _| w.what_if_view(picks)) {
            self.view = view;
            cx.notify();
        }
    }

    /// Picks `pick`, or drops it when it is picked already. One element holds
    /// one pick.
    pub fn toggle(&mut self, pick: Pick, cx: &mut Context<Self>) {
        let mut picks = self.view.picks.clone();
        let had = picks.contains(&pick);
        picks.retain(|p| !p.same_target(pick));
        if !had {
            picks.push(pick);
        }
        self.show(&picks, cx);
    }

    /// What a click on a state does: the state the element has already drops
    /// the pick, any other one is picked.
    fn choose(&mut self, pick: Pick, cx: &mut Context<Self>) {
        if self.view.choices.iter().any(|c| c.current == pick) {
            let mut picks = self.view.picks.clone();
            picks.retain(|p| !p.same_target(pick));
            self.show(&picks, cx);
        } else {
            self.toggle(pick, cx);
        }
    }

    /// Forgets every pick. The project was never changed.
    pub fn discard(&mut self, cx: &mut Context<Self>) {
        self.show(&[], cx);
    }

    /// Makes the picked changes as one undo step.
    pub fn apply(&mut self, cx: &mut Context<Self>) {
        if self.view.picks.is_empty() || self.view.changes.is_err() {
            return;
        }
        let edit = Edit::Batch(self.view.picks.iter().map(|p| p.edit()).collect());
        let me = cx.entity_id();
        let applied = self
            .workbench
            .update(cx, |w, cx| w.apply_edit_skipping(&edit, Some(me), cx))
            .unwrap_or(false);
        if applied {
            self.show(&[], cx);
        }
    }

    fn label(&self, pick: Pick) -> String {
        self.catalog.tr(match pick {
            Pick::Assumption(_, true) => "workbench-what-if-holds",
            Pick::Assumption(_, false) => "workbench-what-if-fails",
            Pick::Condition(_, true) => "workbench-what-if-present",
            Pick::Condition(_, false) => "workbench-what-if-absent",
            Pick::Control(_, ControlStatus::Implemented) => "workbench-what-if-implemented",
            Pick::Control(_, ControlStatus::Planned) => "workbench-what-if-planned",
            Pick::Control(_, _) => "workbench-what-if-off",
        })
    }
}

impl Render for WhatIfTab {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let is_dark = cx.theme().is_dark();
        let t = if is_dark { &self.dark } else { &self.light }.clone();
        let muted = color(&t.ink_muted);
        let picked: Vec<Pick> = self.view.picks.clone();
        let mut ix = 0usize;
        let mut group = "";
        let mut choices = Vec::with_capacity(self.view.choices.len());
        for choice in &self.view.choices {
            let heading = match choice.current {
                Pick::Assumption(..) => "assumptions",
                Pick::Condition(..) => "conditions",
                Pick::Control(..) => "what-if-controls",
            };
            if heading != group {
                group = heading;
                choices.push(section_heading(self.catalog.tr(heading), muted).pt_3());
            }
            let changed = picked.iter().any(|p| p.same_target(choice.current));
            let states = choice.options.iter().map(|&pick| {
                ix += 1;
                let state = if picked.contains(&pick) {
                    Segment::Picked
                } else if pick == choice.current && !changed {
                    Segment::Current
                } else {
                    Segment::Other
                };
                segment(("what-if-pick", ix), self.label(pick), state, &t)
                    .on_click(cx.listener(move |this, _, _, cx| this.choose(pick, cx)))
            });
            let states = segments(&t).children(states.collect::<Vec<_>>());
            choices.push(
                v_flex()
                    .gap_1()
                    .py_2()
                    .border_b_1()
                    .border_color(color(&t.line))
                    .child(div().text_sm().child(said(choice.name.clone())))
                    .child(h_flex().child(states)),
            );
        }
        let message = |key: &str| {
            v_flex().child(
                div()
                    .text_xs()
                    .text_color(muted)
                    .child(said(self.catalog.tr(key))),
            )
        };
        let preview = match &self.view.changes {
            Err(why) => v_flex().child(
                div()
                    .text_xs()
                    .text_color(color(&t.error))
                    .child(said(why.clone())),
            ),
            Ok(_) if self.view.picks.is_empty() => message("workbench-what-if-pick"),
            Ok(changes) if changes.is_empty() => message("workbench-what-if-none"),
            Ok(changes) => v_flex().children(changes.iter().map(|c| {
                let pill = |risk: &Option<RiskView>| match risk {
                    Some(r) => {
                        let (bg, fg) = tone_pill_colors(r.tone, is_dark, &t);
                        pill_box(bg, fg).child(said(r.label.clone()))
                    }
                    None => {
                        pill_box(color(&t.raised), muted).child(said(self.catalog.tr("not-rated")))
                    }
                };
                let step = |key: &str, (old, new): &(Option<RiskView>, Option<RiskView>)| {
                    (old != new).then(|| {
                        h_flex()
                            .gap_2()
                            .text_xs()
                            .child(
                                div()
                                    .w(px(150.))
                                    .text_color(muted)
                                    .child(said(self.catalog.tr(key))),
                            )
                            .child(pill(old))
                            .child(div().text_color(muted).child("→"))
                            .child(pill(new))
                    })
                };
                v_flex()
                    .gap_1()
                    .py_2()
                    .border_b_1()
                    .border_color(color(&t.line))
                    .child(div().text_sm().font_semibold().child(said(c.name.clone())))
                    .children(step("workbench-what-if-inherent", &c.inherent))
                    .children(step("workbench-what-if-residual", &c.residual))
            })),
        };
        let nothing = self.view.picks.is_empty();
        let buttons = h_flex()
            .gap_2()
            .child(
                Button::new("what-if-apply")
                    .primary()
                    .xsmall()
                    .label(self.catalog.tr("workbench-what-if-apply"))
                    .disabled(nothing || self.view.read_only || self.view.changes.is_err())
                    .on_click(cx.listener(|this, _, _, cx| this.apply(cx))),
            )
            .child(
                Button::new("what-if-discard")
                    .ghost()
                    .xsmall()
                    .label(self.catalog.tr("workbench-what-if-discard"))
                    .disabled(nothing)
                    .on_click(cx.listener(|this, _, _, cx| this.discard(cx))),
            );
        let crumbs = [self.project_name.clone(), self.title.clone()];
        v_flex()
            .id("what-if-tab")
            .holds_keyboard(&self.focus_handle)
            .size_full()
            .bg(color(&t.surface))
            .text_color(color(&t.ink))
            .child(breadcrumb_bar(&crumbs, None, &t))
            .child(
                columns()
                    .child(
                        div()
                            .id("what-if-choices")
                            .w(px(360.))
                            .h_full()
                            .flex_shrink_0()
                            .overflow_y_scroll()
                            .p_3()
                            .border_r_1()
                            .border_color(color(&t.line))
                            .children(choices),
                    )
                    .child(
                        div()
                            .id("what-if-preview")
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .overflow_y_scroll()
                            .p_3()
                            .flex()
                            .flex_col()
                            .gap_2()
                            .child(buttons)
                            .child(preview),
                    ),
            )
    }
}
