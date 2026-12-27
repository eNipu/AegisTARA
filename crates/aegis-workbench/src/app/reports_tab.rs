//! Reports tab (`Reports3.dc.html`): the report profile on the left, a live
//! summary of what the report prints on the right. The profile and the
//! summary come from `aegis_client::report`; this view only draws them.

use std::rc::Rc;

use aegis_client::i18n::Catalog;
use aegis_client::report::preview::{
    ReportPreview, SECTION_SWITCHES, section_enabled, set_section,
};
use aegis_client::report::{
    Classification, ExportKind, ReportLanguage, ReportOptions, ReportProfile,
};
use gpui::prelude::FluentBuilder as _;
use gpui::{
    Context, FocusHandle, InteractiveElement as _, IntoElement, ParentElement as _, Render,
    SharedString, StatefulInteractiveElement as _, Styled as _, Subscription, WeakEntity, Window,
    div, px,
};
use gpui_component::button::Button;
use gpui_component::{
    ActiveTheme as _, Disableable as _, Sizable as _, StyledExt as _, h_flex, v_flex,
};

use super::color;
use super::panels::dock_panel;
use super::widgets::{
    HoldsKeyboard as _, Pressable as _, breadcrumb_bar, columns, said, section_heading, styled_chip,
};
use super::workbench::Workbench;
use crate::theme::{Tokens, dark, light};

/// Each language: the key in its element ID, its message and its value.
const LANGUAGES: [(&str, &str, ReportLanguage); 3] = [
    ("English", "report-language-en", ReportLanguage::English),
    ("Japanese", "report-language-ja", ReportLanguage::Japanese),
    ("Bilingual", "report-bilingual", ReportLanguage::Bilingual),
];

/// Each mark: the key in its element ID, its message and its value.
const CLASSIFICATIONS: [(&str, &str, Classification); 4] = [
    ("None", "report-classification-none", Classification::None),
    (
        "Internal",
        "classification-internal",
        Classification::Internal,
    ),
    (
        "Confidential",
        "classification-confidential",
        Classification::Confidential,
    ),
    ("Secret", "classification-secret", Classification::Secret),
];

const EXPORTS: [(&str, ExportKind); 6] = [
    ("HTML", ExportKind::Report),
    ("PDF", ExportKind::ReportPdf),
    ("DOCX", ExportKind::ReportDocx),
    ("XLSX", ExportKind::ReportXlsx),
    ("CSV", ExportKind::RiskRegister),
    ("report-export-test-plan", ExportKind::TestPlan),
];

/// The report profile form with a live summary.
pub struct ReportsTab {
    focus_handle: FocusHandle,
    title: SharedString,
    project_name: SharedString,
    catalog: Rc<Catalog>,
    profile: ReportProfile,
    preview: ReportPreview,
    systems: Vec<String>,
    source_status: Option<String>,
    workbench: WeakEntity<Workbench>,
    _subscription: Option<Subscription>,
    light: Tokens,
    dark: Tokens,
}

dock_panel!(ReportsTab, "ReportsTab");

impl ReportsTab {
    /// Builds the tab with the initial profile and its preview.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        title: SharedString,
        project_name: SharedString,
        catalog: Rc<Catalog>,
        (profile, preview): (ReportProfile, ReportPreview),
        systems: Vec<String>,
        source_status: Option<String>,
        workbench: WeakEntity<Workbench>,
        cx: &mut Context<Self>,
    ) -> Self {
        let subscription = workbench.upgrade().map(|wb| {
            cx.observe(&wb, |tab: &mut Self, _, cx| {
                if tab.profile.review_notes {
                    tab.refresh(cx);
                }
            })
        });
        Self {
            focus_handle: cx.focus_handle(),
            title,
            project_name,
            catalog,
            profile,
            preview,
            systems,
            source_status,
            workbench,
            _subscription: subscription,
            light: light(),
            dark: dark(),
        }
    }

    /// The profile being edited.
    #[must_use]
    pub fn profile(&self) -> &ReportProfile {
        &self.profile
    }

    /// The summary of the report the profile prints.
    #[must_use]
    pub fn preview(&self) -> &ReportPreview {
        &self.preview
    }

    /// Rebuilds the summary from the project, for example after an edit.
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        let opts = ReportOptions {
            profile: self.profile.clone(),
            ..ReportOptions::default()
        };
        if let Ok((p, systems, name)) = self.workbench.read_with(cx, |wb, _| {
            (
                wb.report_preview(&opts),
                wb.system_names(),
                SharedString::from(wb.project_name().to_owned()),
            )
        }) {
            self.preview = p;
            self.systems = systems;
            self.project_name = name;
        }
        cx.notify();
    }

    /// Shows `preview`, built by the workbench after an edit.
    pub fn set_preview(
        &mut self,
        project_name: SharedString,
        preview: ReportPreview,
        systems: Vec<String>,
        cx: &mut Context<Self>,
    ) {
        self.project_name = project_name;
        self.preview = preview;
        self.systems = systems;
        cx.notify();
    }

    pub(super) fn set_source_status(&mut self, status: Option<String>, cx: &mut Context<Self>) {
        if self.source_status != status {
            self.source_status = status;
            cx.notify();
        }
    }

    /// Turns a section of the report on or off.
    pub fn set_section(&mut self, key: &str, on: bool, cx: &mut Context<Self>) {
        if set_section(&mut self.profile.sections, key, on) {
            self.refresh(cx);
        }
    }

    /// Includes or omits open review notes in the report profile and preview.
    pub fn set_review_notes(&mut self, on: bool, cx: &mut Context<Self>) {
        if self.profile.review_notes != on {
            self.profile.review_notes = on;
            self.refresh(cx);
        }
    }

    /// Chooses the report language.
    pub fn set_language(&mut self, language: ReportLanguage, cx: &mut Context<Self>) {
        self.profile.language = language;
        self.refresh(cx);
    }

    /// Chooses the classification mark.
    pub fn set_classification(&mut self, c: Classification, cx: &mut Context<Self>) {
        self.profile.branding.classification = c;
        self.refresh(cx);
    }

    /// Includes or excludes `name` from the system scope filter.
    pub fn toggle_system(&mut self, name: &str, cx: &mut Context<Self>) {
        if let Some(pos) = self.profile.filters.systems.iter().position(|s| s == name) {
            self.profile.filters.systems.remove(pos);
        } else {
            self.profile.filters.systems.push(name.to_owned());
        }
        self.refresh(cx);
    }

    /// Clears the system filter so every system is included.
    pub fn clear_systems(&mut self, cx: &mut Context<Self>) {
        if !self.profile.filters.systems.is_empty() {
            self.profile.filters.systems.clear();
            self.refresh(cx);
        }
    }

    /// Prompts for a destination path and writes the selected export format.
    pub fn export(&mut self, kind: ExportKind, window: &mut Window, cx: &mut Context<Self>) {
        let Some(wb) = self.workbench.upgrade() else {
            return;
        };
        let opts = ReportOptions {
            profile: self.profile.clone(),
            ..ReportOptions::default()
        };
        wb.update(cx, |w, cx| w.export_report(kind, opts, window, cx));
    }

    fn tokens(&self, cx: &Context<Self>) -> &Tokens {
        if cx.theme().is_dark() {
            &self.dark
        } else {
            &self.light
        }
    }
}

impl Render for ReportsTab {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.tokens(cx).clone();
        let (line, ink, muted) = (color(&t.line), color(&t.ink), color(&t.ink_muted));
        let (wash, accent) = (color(&t.accent_wash), color(&t.accent));
        let chip = |id: SharedString, label: &str, on: bool| {
            let base = if on {
                styled_chip(wash, accent)
            } else {
                styled_chip(color(&t.surface), line)
            };
            base.id(id)
                .aria_toggled(on.into())
                .cursor_pointer()
                .text_color(if on { ink } else { muted })
                .child(said(label.to_owned()))
        };

        let sections = SECTION_SWITCHES.iter().map(|(key, label)| {
            let on = section_enabled(&self.profile.sections, key).unwrap_or(false);
            let key = *key;
            chip(
                format!("report-section-{key}").into(),
                &self.catalog.tr(label),
                on,
            )
            .pressable()
            .on_click(cx.listener(move |this, _, _, cx| {
                let now = section_enabled(&this.profile.sections, key).unwrap_or(false);
                this.set_section(key, !now, cx);
            }))
        });
        let languages = LANGUAGES.iter().map(|(key, label, l)| {
            let l = *l;
            chip(
                format!("report-language-{key}").into(),
                &self.catalog.tr(label),
                self.profile.language == l,
            )
            .pressable()
            .on_click(cx.listener(move |this, _, _, cx| this.set_language(l, cx)))
        });
        let review_notes_label = self.catalog.tr("section-review-notes");
        let review_notes = chip(
            "report-review-notes".into(),
            &review_notes_label,
            self.profile.review_notes,
        )
        .pressable()
        .on_click(
            cx.listener(|this, _, _, cx| this.set_review_notes(!this.profile.review_notes, cx)),
        );
        let marks = CLASSIFICATIONS.iter().map(|(key, label, c)| {
            let c = *c;
            chip(
                format!("report-classification-{key}").into(),
                &self.catalog.tr(label),
                self.profile.branding.classification == c,
            )
            .pressable()
            .on_click(cx.listener(move |this, _, _, cx| this.set_classification(c, cx)))
        });
        let all_systems = chip(
            "report-systems-all".into(),
            &self.catalog.tr("report-all-systems"),
            self.profile.filters.systems.is_empty(),
        )
        .pressable()
        .on_click(cx.listener(|this, _, _, cx| this.clear_systems(cx)));
        let unavailable = self
            .profile
            .filters
            .systems
            .iter()
            .filter(|name| !self.systems.contains(name));
        let invalid_scope = unavailable.clone().next().is_some();
        let system_chips = self
            .systems
            .iter()
            .chain(unavailable)
            .enumerate()
            .map(|(ix, name)| {
                let selected = self.profile.filters.systems.iter().any(|s| s == name);
                let sys_name = name.clone();
                chip(format!("report-system-{ix}").into(), name, selected)
                    .pressable()
                    .on_click(cx.listener(move |this, _, _, cx| this.toggle_system(&sys_name, cx)))
            });
        let export_buttons = EXPORTS.iter().map(|(label, kind)| {
            let kind = *kind;
            Button::new(format!("report-export-{label}"))
                .xsmall()
                .label(match kind {
                    ExportKind::TestPlan => self.catalog.tr(label),
                    _ => (*label).to_owned(),
                })
                .disabled(invalid_scope || self.source_status.is_some())
                .on_click(cx.listener(move |this, _, window, cx| this.export(kind, window, cx)))
        });

        let heading = |id: &str| section_heading(self.catalog.tr(id), muted);
        let form = v_flex()
            .id("report-form")
            .w(px(340.))
            .flex_shrink_0()
            .overflow_y_scroll()
            .gap_2()
            .p_3()
            .border_r_1()
            .border_color(line)
            .child(heading("report-pick-language"))
            .child(h_flex().flex_wrap().gap_1().children(languages))
            .when(!self.systems.is_empty() || invalid_scope, |d| {
                d.child(heading("report-systems")).child(
                    h_flex()
                        .flex_wrap()
                        .gap_1()
                        .child(all_systems)
                        .children(system_chips),
                )
            })
            .child(heading("report-pick-sections"))
            .child(
                h_flex()
                    .flex_wrap()
                    .gap_1()
                    .children(sections)
                    .child(review_notes),
            )
            .child(heading("report-pick-classification"))
            .child(h_flex().flex_wrap().gap_1().children(marks))
            .child(heading("report-pick-export"))
            .child(h_flex().flex_wrap().gap_1().children(export_buttons))
            .children(
                self.source_status
                    .iter()
                    .map(|status| div().text_color(muted).child(said(status.clone()))),
            );

        let rows = self.preview.sections.iter().map(|s| {
            h_flex()
                .gap_2()
                .py_1()
                .border_b_1()
                .border_color(line)
                .child(div().flex_1().child(said(s.title.clone())))
                .child(div().text_color(muted).child(said(self.catalog.tr_with(
                    "report-section-size",
                    &[
                        ("blocks", &s.blocks.to_string()),
                        ("rows", &s.rows.to_string()),
                    ],
                ))))
        });
        let preview = v_flex()
            .id("report-preview")
            .flex_1()
            .overflow_y_scroll()
            .gap_2()
            .p_3()
            .child(
                div()
                    .text_lg()
                    .font_semibold()
                    .child(said(self.preview.title.clone())),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(muted)
                    .child(said(self.preview.watermark.clone())),
            )
            .children(rows);

        let crumbs = [self.project_name.clone(), self.title.clone()];
        v_flex()
            .id("reports-tab")
            .holds_keyboard(&self.focus_handle)
            .size_full()
            .text_sm()
            .text_color(ink)
            .bg(color(&t.surface))
            .child(breadcrumb_bar(&crumbs, None, &t))
            .child(columns().child(form).child(preview))
    }
}
