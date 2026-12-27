//! Analysis tabs for the attacker profile and configuration conditions.

use std::rc::Rc;

use aegis_client::assumptions::{AssumptionsView, assumptions_view};
use aegis_client::attacker_profile::{
    AttackerProfileView, reset_edit, scalability_edit, select_all_attacker_types_edit,
    select_all_factor_edit, toggle_attacker_type_edit, toggle_chip_edit,
};
use aegis_client::commands::Edit;
use aegis_client::configuration::ConfigurationView;
use aegis_client::i18n::Catalog;
use aegis_client::view::UiState;
use aegis_client::workspace::Workspace;
use aegis_model::Project;
use gpui::{
    Context, FocusHandle, InteractiveElement as _, IntoElement, ParentElement as _, Render,
    SharedString, StatefulInteractiveElement as _, Styled as _, WeakEntity, Window, div, px,
};
use gpui_component::{ActiveTheme as _, StyledExt as _, h_flex, v_flex};

use super::color;
use super::panels::dock_panel;
use super::widgets::{
    HoldsKeyboard as _, Pressable as _, Segment, breadcrumb_bar, said, section_heading, segment,
    segments, styled_chip,
};
use super::workbench::Workbench;
use crate::theme::{Tokens, dark, light};

/// Analysis views built from the project.
#[derive(Clone)]
pub struct SettingsViews {
    /// The attacker profile (APL-01 to APL-07).
    pub attacker: AttackerProfileView,
    /// The configuration conditions.
    pub configuration: ConfigurationView,
    /// The assumptions.
    pub assumptions: AssumptionsView,
}

impl SettingsViews {
    /// Builds both views from `ws`.
    #[must_use]
    pub fn build(ws: &Workspace, catalog: &Catalog) -> Self {
        Self {
            attacker: aegis_client::attacker_profile::attacker_profile_view(ws, catalog),
            configuration: aegis_client::configuration::configuration_view(ws, catalog),
            assumptions: assumptions_view(ws, &UiState::default(), catalog),
        }
    }
}

/// The analysis view displayed by a tab.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum AnalysisPage {
    /// Configuration conditions.
    Configurations,
    /// Attacker profile.
    AttackerProfile,
}

/// A tab for editing project analysis inputs.
pub struct SettingsTab {
    focus_handle: FocusHandle,
    title: SharedString,
    project_name: SharedString,
    page: AnalysisPage,
    views: SettingsViews,
    catalog: Rc<Catalog>,
    workbench: WeakEntity<Workbench>,
    light: Tokens,
    dark: Tokens,
}

dock_panel!(SettingsTab, "SettingsTab");

impl SettingsTab {
    /// Builds the tab around `views`.
    pub fn new(
        title: SharedString,
        project_name: SharedString,
        page: AnalysisPage,
        views: SettingsViews,
        catalog: Rc<Catalog>,
        workbench: WeakEntity<Workbench>,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            focus_handle: cx.focus_handle(),
            title,
            project_name,
            page,
            views,
            catalog,
            workbench,
            light: light(),
            dark: dark(),
        }
    }

    /// The views on show.
    #[must_use]
    pub fn views(&self) -> &SettingsViews {
        &self.views
    }

    /// Shows `views`, built by the workbench after an edit.
    pub fn set_views(
        &mut self,
        project_name: SharedString,
        views: SettingsViews,
        cx: &mut Context<Self>,
    ) {
        self.project_name = project_name;
        self.views = views;
        cx.notify();
    }

    /// Applies the edit `build` makes from the project, then rebuilds the views.
    pub fn run(&mut self, build: impl FnOnce(&Project) -> Edit, cx: &mut Context<Self>) {
        let Some(wb) = self.workbench.upgrade() else {
            return;
        };
        let me = cx.entity_id();
        wb.update(cx, |w, cx| {
            let edit = build(w.workspace().project());
            w.apply_edit_skipping(&edit, Some(me), cx);
        });
        self.views = wb.read(cx).settings_views();
        cx.notify();
    }

    /// Switches a condition on or off.
    pub fn set_condition(
        &mut self,
        condition: aegis_model::ConditionId,
        present: bool,
        cx: &mut Context<Self>,
    ) {
        self.run(|_| Edit::SetConditionPresent { condition, present }, cx);
    }

    /// Says whether an assumption holds.
    pub fn set_assumption(
        &mut self,
        assumption: aegis_model::AssumptionId,
        holds: bool,
        cx: &mut Context<Self>,
    ) {
        self.run(|_| Edit::SetAssumptionHolds { assumption, holds }, cx);
    }

    fn tokens(&self, cx: &Context<Self>) -> &Tokens {
        if cx.theme().is_dark() {
            &self.dark
        } else {
            &self.light
        }
    }
}

impl Render for SettingsTab {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.tokens(cx).clone();
        let (line, ink, muted) = (color(&t.line), color(&t.ink), color(&t.ink_muted));
        let (wash, accent, surface) = (color(&t.accent_wash), color(&t.accent), color(&t.surface));
        let chip = |id: SharedString, label: &str, on: bool| {
            let base = if on {
                styled_chip(wash, accent)
            } else {
                styled_chip(surface, line)
            };
            base.id(id)
                .cursor_pointer()
                .text_color(if on { ink } else { muted })
                .child(said(label.to_owned()))
        };
        let a = &self.views.attacker;

        let factors = a.factors.iter().map(|col| {
            let factor = col.factor;
            let all = chip(
                format!("attacker-all-{}", col.key).into(),
                &self.catalog.tr("attacker-profile-all"),
                col.all_selected,
            )
            .pressable()
            .on_click(cx.listener(move |this, _, _, cx| {
                this.run(|p| select_all_factor_edit(p, factor), cx);
            }));
            let chips = col.levels.iter().map(|lv| {
                let (factor, level) = (lv.factor, lv.level);
                chip(
                    format!("attacker-chip-{}", lv.key).into(),
                    &lv.label,
                    lv.included,
                )
                .pressable()
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.run(|p| toggle_chip_edit(p, factor, level), cx);
                }))
            });
            v_flex()
                .gap_1()
                .child(section_heading(col.label.to_uppercase(), muted))
                .child(h_flex().flex_wrap().gap_1().child(all).children(chips))
        });
        let types = a.attacker_types.iter().map(|ty| {
            let at = ty.attacker_type;
            chip(
                format!("attacker-type-{}", ty.key).into(),
                &ty.label,
                ty.included,
            )
            .pressable()
            .on_click(cx.listener(move |this, _, _, cx| {
                this.run(|p| toggle_attacker_type_edit(p, at), cx);
            }))
        });
        let scalability = a.scalability_options.iter().map(|o| {
            let mode = o.mode;
            chip(
                format!("attacker-scalability-{}", o.label).into(),
                &o.label,
                o.selected,
            )
            .pressable()
            .on_click(cx.listener(move |this, _, _, cx| {
                this.run(|p| scalability_edit(p, mode), cx);
            }))
        });
        let reset = chip(
            "attacker-reset".into(),
            &self.catalog.tr("attacker-profile-reset"),
            false,
        )
        .pressable()
        .on_click(cx.listener(|this, _, _, cx| this.run(|_| reset_edit(), cx)));
        let all_types = chip(
            "attacker-type-all".into(),
            &self.catalog.tr("attacker-profile-all"),
            a.all_attacker_types_selected,
        )
        .pressable()
        .on_click(cx.listener(|this, _, _, cx| {
            this.run(select_all_attacker_types_edit, cx);
        }));

        let attacker = v_flex()
            .gap_2()
            .child(
                div()
                    .text_base()
                    .font_semibold()
                    .child(said(self.title.clone())),
            )
            .child(div().text_color(muted).child(said(a.explainer.clone())))
            .children(factors)
            .child(section_heading(
                a.attacker_types_label.to_uppercase(),
                muted,
            ))
            .child(
                h_flex()
                    .flex_wrap()
                    .gap_1()
                    .child(all_types)
                    .children(types),
            )
            .child(section_heading(
                self.catalog
                    .tr("attacker-profile-scalability")
                    .to_uppercase(),
                muted,
            ))
            .child(h_flex().flex_wrap().gap_1().children(scalability))
            .child(
                h_flex().gap_2().items_center().child(reset).child(
                    div()
                        .text_xs()
                        .text_color(muted)
                        .child(said(self.catalog.tr_with(
                            "attacker-profile-excluded",
                            &[("n", &a.excluded_total.to_string())],
                        ))),
                ),
            );

        let cv = &self.views.configuration;
        let switch = |visual: &str, on: bool, yes: &str, no: &str| {
            [(true, yes), (false, no)].map(|(value, key)| {
                let state = if value == on {
                    Segment::Current
                } else {
                    Segment::Other
                };
                let value = if value { "on" } else { "off" };
                let id = SharedString::from(format!("switch-{visual}-{value}"));
                segment(id, self.catalog.tr(key), state, &t)
            })
        };
        let row = |visual: &str, name: &str, note: String, control: gpui::Div| {
            h_flex()
                .gap_3()
                .items_center()
                .py_2()
                .border_b_1()
                .border_color(line)
                .child(
                    div()
                        .w(px(44.))
                        .flex_shrink_0()
                        .text_color(muted)
                        .child(said(visual.to_owned())),
                )
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .child(div().child(said(name.to_owned())))
                        .child(div().text_xs().text_color(muted).child(said(note))),
                )
                .child(control)
        };
        let rows = cv.rows.iter().map(|r| {
            let id = r.id;
            let [on, off] = switch(
                &r.visual_id,
                r.present,
                "workbench-what-if-present",
                "workbench-what-if-absent",
            );
            let note = self.catalog.tr_with(
                "configuration-needed-by",
                &[
                    ("elements", &r.needed_by_elements.to_string()),
                    ("steps", &r.needed_by_steps.to_string()),
                ],
            );
            row(
                &r.visual_id,
                &r.name,
                note,
                segments(&t)
                    .child(on.on_click(cx.listener(move |this, _, _, cx| {
                        this.set_condition(id, true, cx);
                    })))
                    .child(off.on_click(cx.listener(move |this, _, _, cx| {
                        this.set_condition(id, false, cx);
                    }))),
            )
        });
        let av = &self.views.assumptions;
        let assumptions = av.rows.iter().map(|r| {
            let id = r.id;
            let [on, off] = switch(
                &r.visual_id,
                r.holds,
                "workbench-what-if-holds",
                "workbench-what-if-fails",
            );
            let note = if r.excludes == 0 {
                String::new()
            } else {
                self.catalog
                    .tr_with("assumption-rules-out", &[("n", &r.excludes.to_string())])
            };
            row(
                &r.visual_id,
                &r.name,
                note,
                segments(&t)
                    .child(on.on_click(cx.listener(move |this, _, _, cx| {
                        this.set_assumption(id, true, cx);
                    })))
                    .child(off.on_click(cx.listener(move |this, _, _, cx| {
                        this.set_assumption(id, false, cx);
                    }))),
            )
        });
        let empty = |none: bool, key: &str| {
            none.then(|| div().text_color(muted).child(said(self.catalog.tr(key))))
        };
        let part = |key: &str, text: &str| {
            v_flex()
                .gap_1()
                .child(
                    div()
                        .text_base()
                        .font_semibold()
                        .child(said(self.catalog.tr(key))),
                )
                .child(div().text_color(muted).child(said(text.to_owned())))
        };
        let conditions = v_flex()
            .gap_6()
            .child(
                part("conditions", &cv.explainer)
                    .children(rows)
                    .children(empty(cv.rows.is_empty(), "configuration-none")),
            )
            .child(
                part("assumptions", &av.explainer)
                    .children(assumptions)
                    .children(empty(av.rows.is_empty(), "assumptions-none")),
            );
        let body = match self.page {
            AnalysisPage::AttackerProfile => attacker,
            AnalysisPage::Configurations => conditions,
        };

        let crumbs = [self.project_name.clone(), self.title.clone()];
        v_flex()
            .holds_keyboard(&self.focus_handle)
            .size_full()
            .bg(surface)
            .child(breadcrumb_bar(&crumbs, None, &t))
            .child(
                div()
                    .id("settings-tab")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(
                        v_flex()
                            .gap_4()
                            .p_3()
                            .max_w(px(760.))
                            .text_sm()
                            .text_color(ink)
                            .child(body),
                    ),
            )
    }
}
