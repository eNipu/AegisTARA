//! v3 Overview tab: Process Map cards, Inherent vs. Residual Risk distribution
//! bars, Top Risks list, and Element Counts — driven exclusively by
//! `aegis_client::pages::{overview, process_map}` (`Overview3.dc.html`).

use std::rc::Rc;

use aegis_client::explorer::{ExplorerKey, Folder, Owner};
use aegis_client::i18n::Catalog;
use aegis_client::pages::{
    Count, Overview, ProcessMapBox, RiskRow, overview_words, process_map_in,
};
use aegis_client::systems::SystemView;
use aegis_client::table::Tone;
use aegis_client::view::{PageGroup, Selection};
use aegis_client::workspace::Workspace;
use gpui::prelude::FluentBuilder as _;
use gpui::{
    Context, Div, FocusHandle, InteractiveElement as _, IntoElement, ParentElement as _, Render,
    SharedString, Stateful, StatefulInteractiveElement as _, Styled as _, WeakEntity, Window, div,
    px,
};
use gpui_component::{ActiveTheme as _, StyledExt as _, h_flex, v_flex};

use super::color;
use super::panels::dock_panel;
use super::widgets::{
    HoldsKeyboard as _, Pressable as _, breadcrumb_bar, pill_box, said, section_heading,
    tone_pill_colors,
};
use super::workbench::Workbench;
use crate::theme::{Tokens, dark, light};

/// Maps a process-map [`PageGroup`] to the workbench folder that represents it.
fn folder_for_group(group: PageGroup) -> Folder {
    match group {
        PageGroup::ItemDefinition => Folder::ItemDefinition,
        PageGroup::Impact => Folder::Damage,
        PageGroup::AssetsThreats => Folder::Assets,
        PageGroup::Feasibility => Folder::Threats,
        PageGroup::Risk => Folder::Risks,
        PageGroup::Outputs => Folder::Goals,
        PageGroup::Project => Folder::Problems,
    }
}

/// Center dock Overview tab (`S3 Overview3.dc.html`).
pub struct OverviewTab {
    focus_handle: FocusHandle,
    title: SharedString,
    project_name: SharedString,
    methodology: SharedString,
    overview: Overview,
    process: Vec<ProcessMapBox>,
    catalog: Rc<Catalog>,
    workbench: WeakEntity<Workbench>,
    sample_offer: Option<SharedString>,
    light: Tokens,
    dark: Tokens,
}

dock_panel!(OverviewTab, "OverviewTab");

impl OverviewTab {
    /// Creates an Overview tab from `ws`.
    pub fn new(
        title: SharedString,
        project_name: SharedString,
        ws: &Workspace,
        catalog: Rc<Catalog>,
        workbench: WeakEntity<Workbench>,
        cx: &mut Context<Self>,
    ) -> Self {
        let methodology = SharedString::from(ws.project().methodology().label().to_owned());
        let ov = overview_words(ws, &SystemView::all(), &catalog);
        let process = process_map_in(ws, 0, &catalog);
        Self {
            focus_handle: cx.focus_handle(),
            title,
            project_name,
            methodology,
            overview: ov,
            process,
            catalog,
            workbench,
            sample_offer: None,
            light: light(),
            dark: dark(),
        }
    }

    /// Rebuilds the overview snapshot from `ws`.
    pub fn refresh(
        &mut self,
        title: SharedString,
        project_name: SharedString,
        ws: &Workspace,
        cx: &mut Context<Self>,
    ) {
        self.title = title;
        self.project_name = project_name;
        self.methodology = SharedString::from(ws.project().methodology().label().to_owned());
        self.overview = overview_words(ws, &SystemView::all(), &self.catalog);
        self.process = process_map_in(ws, 0, &self.catalog);
        cx.notify();
    }

    /// Sets the label of the "Add the sample TARA" button, or hides it.
    pub fn set_sample_offer(&mut self, label: Option<SharedString>, cx: &mut Context<Self>) {
        if self.sample_offer != label {
            self.sample_offer = label;
            cx.notify();
        }
    }

    /// Whether the "Add the sample TARA" button is shown.
    #[must_use]
    pub fn sample_offer(&self) -> bool {
        self.sample_offer.is_some()
    }

    /// Current overview data (for tests and inspection).
    #[must_use]
    pub fn overview(&self) -> &Overview {
        &self.overview
    }

    /// Current process map boxes (for tests and inspection).
    #[must_use]
    pub fn process_boxes(&self) -> &[ProcessMapBox] {
        &self.process
    }

    fn render_distribution_card(
        &self,
        id: &'static str,
        heading: String,
        counts: &[Count],
        tokens: &Tokens,
        dark_mode: bool,
    ) -> Stateful<Div> {
        let ink = color(&tokens.ink);
        let muted = color(&tokens.ink_muted);
        let line = color(&tokens.line);
        let raised = color(&tokens.raised);
        let total: usize = counts.iter().map(|c| c.count).sum();
        let max_count = counts.iter().map(|c| c.count).max().unwrap_or(1).max(1);
        let wb = self.workbench.clone();

        let bars = counts.iter().enumerate().map(|(ix, c)| {
            let (bg, fg) = tone_pill_colors(c.tone, dark_mode, tokens);
            let width_px = if c.count == 0 {
                0.0
            } else {
                (c.count as f32 / max_count as f32) * 180.0
            };
            let bar_fill = if c.tone == Tone::Unrated {
                color(&tokens.line_strong)
            } else {
                fg
            };
            h_flex()
                .id((id, ix))
                .items_center()
                .gap_2()
                .child(
                    div()
                        .w(px(82.))
                        .flex_shrink_0()
                        .child(pill_box(bg, fg).child(said(c.label.clone()))),
                )
                .child(
                    div()
                        .w(px(180.))
                        .h(px(10.))
                        .rounded_sm()
                        .bg(raised)
                        .overflow_hidden()
                        .when(c.count > 0, |d| {
                            d.child(div().h_full().w(px(width_px.max(6.0))).bg(bar_fill))
                        }),
                )
                .child(
                    div()
                        .w(px(28.))
                        .text_xs()
                        .font_semibold()
                        .text_color(ink)
                        .child(said(c.count.to_string())),
                )
        });

        v_flex()
            .id(id)
            .flex_1()
            .min_w(px(300.))
            .p_3()
            .gap_2()
            .rounded_md()
            .bg(color(&tokens.surface))
            .border_1()
            .border_color(line)
            .cursor_pointer()
            .pressable()
            .on_click(move |_, window, cx| {
                let _ = wb.update(cx, |w, cx| {
                    w.open(
                        ExplorerKey::Folder(Owner::Project, Folder::Risks),
                        window,
                        cx,
                    );
                });
            })
            .child(
                h_flex()
                    .items_center()
                    .justify_between()
                    .child(section_heading(heading, muted))
                    .child(
                        div().text_xs().text_color(muted).child(said(
                            self.catalog
                                .tr_with("overview-threats", &[("n", &total.to_string())]),
                        )),
                    ),
            )
            .children(bars)
    }

    fn render_process_map(&self, tokens: &Tokens, dark_mode: bool, cx: &mut Context<Self>) -> Div {
        let glossary_label = SharedString::from(self.catalog.tr("cmd-show-glossary-documents"));
        let ink = color(&tokens.ink);
        let muted = color(&tokens.ink_muted);
        let line = color(&tokens.line);
        let surface = color(&tokens.surface);
        let ok_fg = if dark_mode {
            color("#72DFBD")
        } else {
            color("#005A40")
        };
        let warn_fg = color(&tokens.warning);
        let err_fg = color(&tokens.error);

        let cards = self.process.iter().enumerate().map(|(ix, b)| {
            let folder = folder_for_group(b.group);
            let wb = self.workbench.clone();
            let mark_col = if b.errors > 0 {
                err_fg
            } else if b.findings > 0 {
                warn_fg
            } else {
                ok_fg
            };
            let clauses = b.clause_refs.join(" · ");
            let is_outputs = b.group == PageGroup::Outputs;
            let glossary_label = glossary_label.clone();
            v_flex()
                .id(("overview-process-card", ix))
                .when(is_outputs, |d| {
                    d.debug_selector(|| "overview-outputs-card".to_owned())
                })
                .when(b.group == PageGroup::ItemDefinition, |d| {
                    d.debug_selector(|| "overview-item-card".to_owned())
                })
                .w(px(195.))
                .p_2p5()
                .gap_1()
                .rounded_md()
                .bg(surface)
                .border_1()
                .border_color(line)
                .cursor_pointer()
                .pressable()
                .on_click(move |_, window, cx| {
                    let _ = wb.update(cx, |w, cx| {
                        w.open(ExplorerKey::Folder(Owner::Project, folder), window, cx);
                    });
                })
                .child(
                    h_flex()
                        .items_center()
                        .justify_between()
                        .gap_1()
                        .child(
                            div()
                                .text_xs()
                                .font_semibold()
                                .text_color(ink)
                                .truncate()
                                .child(said(b.label.clone())),
                        )
                        .child(
                            div()
                                .text_xs()
                                .font_semibold()
                                .text_color(mark_col)
                                .child(said(b.mark.clone())),
                        ),
                )
                .child(
                    div()
                        .text_base()
                        .font_semibold()
                        .text_color(ink)
                        .child(said(b.count.to_string())),
                )
                .when(!clauses.is_empty(), |d| {
                    d.child(
                        div()
                            .text_xs()
                            .text_color(muted)
                            .truncate()
                            .child(said(clauses)),
                    )
                })
                .when(is_outputs, |d| {
                    d.child(
                        div()
                            .id("overview-glossary-documents")
                            .debug_selector(|| "overview-glossary-documents".to_owned())
                            .mt_1()
                            .px_1p5()
                            .py_0p5()
                            .rounded_sm()
                            .bg(color(&tokens.raised))
                            .border_1()
                            .border_color(line)
                            .text_xs()
                            .text_color(ink)
                            .pressable()
                            .on_click(cx.listener(|this, _, window, cx| {
                                cx.stop_propagation();
                                let _ = this.workbench.update(cx, |w, cx| {
                                    w.run("show-glossary-documents", window, cx);
                                });
                            }))
                            .child(said(glossary_label)),
                    )
                })
        });

        v_flex()
            .gap_2()
            .child(section_heading(
                self.catalog.tr("overview-process-map"),
                muted,
            ))
            .child(h_flex().flex_wrap().gap_2().children(cards))
    }

    fn render_top_risks(&self, tokens: &Tokens, dark_mode: bool) -> Div {
        let ink = color(&tokens.ink);
        let muted = color(&tokens.ink_muted);
        let line = color(&tokens.line);
        let surface = color(&tokens.surface);

        let rows = self
            .overview
            .top
            .iter()
            .enumerate()
            .map(|(ix, r): (usize, &RiskRow)| {
                let sel = Selection::Threat(r.id);
                let wb = self.workbench.clone();
                let (inh_bg, inh_fg, inh_label) = match &r.inherent {
                    Some(rv) => {
                        let (bg, fg) = tone_pill_colors(rv.tone, dark_mode, tokens);
                        (bg, fg, rv.label.clone())
                    }
                    None => {
                        let (bg, fg) = tone_pill_colors(Tone::Unrated, dark_mode, tokens);
                        (bg, fg, "—".to_owned())
                    }
                };
                let (res_bg, res_fg, res_label) = match &r.residual {
                    Some(rv) => {
                        let (bg, fg) = tone_pill_colors(rv.tone, dark_mode, tokens);
                        (bg, fg, rv.label.clone())
                    }
                    None => {
                        let (bg, fg) = tone_pill_colors(Tone::Unrated, dark_mode, tokens);
                        (bg, fg, "—".to_owned())
                    }
                };

                h_flex()
                    .id(("overview-top-risk", ix))
                    .w_full()
                    .items_center()
                    .gap_2()
                    .px_3()
                    .py_1p5()
                    .border_b_1()
                    .border_color(line)
                    .cursor_pointer()
                    .pressable()
                    .on_click(move |_, window, cx| {
                        let _ = wb.update(cx, |w, cx| w.open_target(sel, window, cx));
                    })
                    .child(
                        div()
                            .w(px(48.))
                            .flex_shrink_0()
                            .text_xs()
                            .font_semibold()
                            .text_color(muted)
                            .child(said(r.visual_id.clone())),
                    )
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .text_xs()
                                    .font_semibold()
                                    .text_color(ink)
                                    .truncate()
                                    .child(said(r.threat.clone())),
                            )
                            .when(!r.asset.is_empty(), |d| {
                                d.child(
                                    div()
                                        .text_xs()
                                        .text_color(muted)
                                        .truncate()
                                        .child(said(r.asset.clone())),
                                )
                            }),
                    )
                    .child(pill_box(inh_bg, inh_fg).child(said(inh_label)))
                    .child(div().text_xs().text_color(muted).child("→"))
                    .child(pill_box(res_bg, res_fg).child(said(res_label)))
                    .when(!r.treatment.is_empty(), |d| {
                        d.child(
                            div()
                                .w(px(72.))
                                .flex_shrink_0()
                                .text_xs()
                                .text_color(muted)
                                .truncate()
                                .child(said(r.treatment.clone())),
                        )
                    })
            });

        let body = if self.overview.top.is_empty() {
            div()
                .p_3()
                .text_xs()
                .text_color(muted)
                .child(said(self.catalog.tr("overview-no-risks")))
        } else {
            v_flex().children(rows)
        };

        v_flex()
            .gap_2()
            .child(section_heading(
                self.catalog.tr("overview-top-risks"),
                muted,
            ))
            .child(
                div()
                    .rounded_md()
                    .bg(surface)
                    .border_1()
                    .border_color(line)
                    .overflow_hidden()
                    .child(body),
            )
    }
}

impl Render for OverviewTab {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let dark_mode = cx.theme().is_dark();
        let tokens = if dark_mode { &self.dark } else { &self.light };
        let ink = color(&tokens.ink);
        let muted = color(&tokens.ink_muted);
        let line = color(&tokens.line);
        let wb_diag = self.workbench.clone();
        let wb_sample = self.workbench.clone();

        let crumbs = [self.project_name.clone(), self.title.clone()];
        let counts = self.overview.counts.iter().map(|c| {
            h_flex()
                .gap_1()
                .px_2()
                .py_0p5()
                .rounded_sm()
                .bg(color(&tokens.surface))
                .border_1()
                .border_color(line)
                .text_xs()
                .child(div().text_color(muted).child(said(c.label.clone())))
                .child(
                    div()
                        .font_semibold()
                        .text_color(ink)
                        .child(said(c.count.to_string())),
                )
        });

        let diag_label = super::status_bar::diagnostics_text(
            self.overview.errors,
            self.overview.warnings,
            &self.catalog,
        );
        let process_map = self.render_process_map(tokens, dark_mode, cx);

        v_flex()
            .id("overview-tab")
            .holds_keyboard(&self.focus_handle)
            .size_full()
            .bg(color(&tokens.sidebar))
            .text_color(ink)
            .child(breadcrumb_bar(&crumbs, None, tokens))
            .child(
                v_flex()
                    .id("overview-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .p_4()
                    .gap_4()
                    .child(
                        h_flex()
                            .items_center()
                            .flex_wrap()
                            .gap_2()
                            .child(
                                div()
                                    .text_lg()
                                    .font_semibold()
                                    .text_color(ink)
                                    .child(said(self.project_name.clone())),
                            )
                            .child(
                                div()
                                    .px_2()
                                    .py_0p5()
                                    .rounded_sm()
                                    .bg(color(&tokens.raised))
                                    .text_xs()
                                    .text_color(muted)
                                    .child(said(self.methodology.clone())),
                            )
                            .children(self.sample_offer.clone().map(|label| {
                                div()
                                    .id("overview-add-sample")
                                    .cursor_pointer()
                                    .px_2()
                                    .py_0p5()
                                    .rounded_sm()
                                    .bg(color(&tokens.raised))
                                    .border_1()
                                    .border_color(line)
                                    .text_xs()
                                    .text_color(ink)
                                    .pressable()
                                    .on_click(move |_, window, cx| {
                                        let _ = wb_sample.update(cx, |w, cx| {
                                            w.run("add-sample", window, cx);
                                        });
                                    })
                                    .child(said(label))
                            }))
                            .child(div().flex_1())
                            .child(
                                div()
                                    .id("overview-open-problems")
                                    .cursor_pointer()
                                    .px_2()
                                    .py_0p5()
                                    .rounded_sm()
                                    .bg(color(&tokens.surface))
                                    .border_1()
                                    .border_color(line)
                                    .text_xs()
                                    .text_color(if self.overview.errors > 0 {
                                        color(&tokens.error)
                                    } else if self.overview.warnings > 0 {
                                        color(&tokens.warning)
                                    } else {
                                        muted
                                    })
                                    .pressable()
                                    .on_click(move |_, window, cx| {
                                        let _ = wb_diag.update(cx, |w, cx| {
                                            w.open_bottom_problems(window, cx);
                                        });
                                    })
                                    .child(said(diag_label)),
                            ),
                    )
                    .child(h_flex().flex_wrap().gap_1p5().children(counts))
                    .child(process_map)
                    .child(
                        h_flex()
                            .flex_wrap()
                            .gap_3()
                            .child(self.render_distribution_card(
                                "overview-inherent-risks",
                                self.catalog.tr("overview-initial-risk"),
                                &self.overview.inherent,
                                tokens,
                                dark_mode,
                            ))
                            .child(self.render_distribution_card(
                                "overview-residual-risks",
                                self.catalog.tr("overview-residual-risk"),
                                &self.overview.residual,
                                tokens,
                                dark_mode,
                            )),
                    )
                    .child(self.render_top_risks(tokens, dark_mode)),
            )
    }
}
