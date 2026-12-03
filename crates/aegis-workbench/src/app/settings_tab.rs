//! Analysis tabs for the attacker profile and configuration conditions.

use aegis_client::attacker_profile::{
    AttackerProfileView, reset_edit, scalability_edit, select_all_attacker_types_edit,
    select_all_factor_edit, toggle_attacker_type_edit, toggle_chip_edit,
};
use aegis_client::commands::Edit;
use aegis_client::configuration::ConfigurationView;
use aegis_client::i18n::Catalog;
use aegis_client::workspace::Workspace;
use aegis_model::Project;
use gpui::{
    Context, FocusHandle, InteractiveElement as _, IntoElement, ParentElement as _, Render,
    SharedString, StatefulInteractiveElement as _, Styled as _, WeakEntity, Window, div, px,
};
use gpui_component::{ActiveTheme as _, StyledExt as _, h_flex, v_flex};

use super::color;
use super::panels::dock_panel;
use super::widgets::{breadcrumb_bar, section_heading, styled_chip};
use super::workbench::Workbench;
use crate::theme::{Tokens, dark, light};

/// Analysis views built from the project.
#[derive(Clone)]
pub struct SettingsViews {
    /// The attacker profile (APL-01 to APL-07).
    pub attacker: AttackerProfileView,
    /// The configuration conditions.
    pub configuration: ConfigurationView,
}

impl SettingsViews {
    /// Builds both views from `ws`.
    #[must_use]
    pub fn build(ws: &Workspace, catalog: &Catalog) -> Self {
        Self {
            attacker: aegis_client::attacker_profile::attacker_profile_view(ws, catalog),
            configuration: aegis_client::configuration::configuration_view(ws, catalog),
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
        workbench: WeakEntity<Workbench>,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            focus_handle: cx.focus_handle(),
            title,
            project_name,
            page,
            views,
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
                .child(label.to_owned())
        };
        let a = &self.views.attacker;

        let factors = a.factors.iter().map(|col| {
            let factor = col.factor;
            let all = chip(
                format!("attacker-all-{}", col.key).into(),
                "All",
                col.all_selected,
            )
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
            .on_click(cx.listener(move |this, _, _, cx| {
                this.run(|p| scalability_edit(p, mode), cx);
            }))
        });
        let reset = chip("attacker-reset".into(), "Reset to default", false)
            .on_click(cx.listener(|this, _, _, cx| this.run(|_| reset_edit(), cx)));
        let all_types = chip(
            "attacker-type-all".into(),
            "All",
            a.all_attacker_types_selected,
        )
        .on_click(cx.listener(|this, _, _, cx| {
            this.run(select_all_attacker_types_edit, cx);
        }));

        let attacker = v_flex()
            .gap_2()
            .child(div().text_base().font_semibold().child(self.title.clone()))
            .child(div().text_color(muted).child(a.explainer.clone()))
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
            .child(section_heading("SCALABILITY", muted))
            .child(h_flex().flex_wrap().gap_1().children(scalability))
            .child(
                h_flex().gap_2().items_center().child(reset).child(
                    div()
                        .text_xs()
                        .text_color(muted)
                        .child(format!("{} excluded", a.excluded_total)),
                ),
            );

        let cv = &self.views.configuration;
        let rows = cv.rows.iter().map(|r| {
            let (id, present) = (r.id, r.present);
            h_flex()
                .gap_2()
                .items_center()
                .py_1()
                .border_b_1()
                .border_color(line)
                .child(
                    chip(
                        format!("condition-{}", r.visual_id).into(),
                        "Present",
                        r.present,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.set_condition(id, !present, cx);
                    })),
                )
                .child(div().text_color(muted).child(r.visual_id.clone()))
                .child(div().flex_1().child(r.name.clone()))
                .child(div().text_xs().text_color(muted).child(format!(
                    "{} elements, {} steps",
                    r.needed_by_elements, r.needed_by_steps
                )))
        });
        let conditions = v_flex()
            .gap_2()
            .child(div().text_base().font_semibold().child(self.title.clone()))
            .child(div().text_color(muted).child(cv.explainer.clone()))
            .children(rows);
        let body = match self.page {
            AnalysisPage::AttackerProfile => attacker,
            AnalysisPage::Configurations => conditions,
        };

        let crumbs = [self.project_name.clone(), self.title.clone()];
        v_flex()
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
