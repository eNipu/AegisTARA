//! Reports tab (`Reports3.dc.html`): the report profile on the left, a live
//! summary of what the report prints on the right. The profile and the
//! summary come from `aegis_client::report`; this view only draws them.

use aegis_client::report::preview::{
    ReportPreview, SECTION_SWITCHES, section_enabled, set_section,
};
use aegis_client::report::{Classification, ReportLanguage, ReportOptions, ReportProfile};
use gpui::{
    Context, FocusHandle, InteractiveElement as _, IntoElement, ParentElement as _, Render,
    SharedString, StatefulInteractiveElement as _, Styled as _, WeakEntity, Window, div, px,
};
use gpui_component::{ActiveTheme as _, StyledExt as _, h_flex, v_flex};

use super::color;
use super::panels::dock_panel;
use super::widgets::{section_heading, styled_chip};
use super::workbench::Workbench;
use crate::theme::{Tokens, dark, light};

const LANGUAGES: [(&str, ReportLanguage); 3] = [
    ("English", ReportLanguage::English),
    ("Japanese", ReportLanguage::Japanese),
    ("Bilingual", ReportLanguage::Bilingual),
];

const CLASSIFICATIONS: [(&str, Classification); 4] = [
    ("None", Classification::None),
    ("Internal", Classification::Internal),
    ("Confidential", Classification::Confidential),
    ("Secret", Classification::Secret),
];

/// The report profile form with a live summary.
pub struct ReportsTab {
    focus_handle: FocusHandle,
    title: SharedString,
    profile: ReportProfile,
    preview: ReportPreview,
    workbench: WeakEntity<Workbench>,
    light: Tokens,
    dark: Tokens,
}

dock_panel!(ReportsTab, "ReportsTab");

impl ReportsTab {
    /// Builds the tab with the default profile and `preview` of it.
    pub fn new(
        title: SharedString,
        preview: ReportPreview,
        workbench: WeakEntity<Workbench>,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            focus_handle: cx.focus_handle(),
            title,
            profile: ReportProfile::default(),
            preview,
            workbench,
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
        if let Ok(p) = self
            .workbench
            .read_with(cx, |wb, _| wb.report_preview(&opts))
        {
            self.preview = p;
        }
        cx.notify();
    }

    /// Shows `preview`, built by the workbench after an edit.
    pub fn set_preview(&mut self, preview: ReportPreview, cx: &mut Context<Self>) {
        self.preview = preview;
        cx.notify();
    }

    /// Turns a section of the report on or off.
    pub fn set_section(&mut self, key: &str, on: bool, cx: &mut Context<Self>) {
        if set_section(&mut self.profile.sections, key, on) {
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
                .cursor_pointer()
                .text_color(if on { ink } else { muted })
                .child(label.to_owned())
        };

        let sections = SECTION_SWITCHES.iter().map(|(key, label)| {
            let on = section_enabled(&self.profile.sections, key).unwrap_or(false);
            let key = *key;
            chip(format!("report-section-{key}").into(), label, on).on_click(cx.listener(
                move |this, _, _, cx| {
                    let now = section_enabled(&this.profile.sections, key).unwrap_or(false);
                    this.set_section(key, !now, cx);
                },
            ))
        });
        let languages = LANGUAGES.iter().map(|(label, l)| {
            let l = *l;
            chip(
                format!("report-language-{label}").into(),
                label,
                self.profile.language == l,
            )
            .on_click(cx.listener(move |this, _, _, cx| this.set_language(l, cx)))
        });
        let marks = CLASSIFICATIONS.iter().map(|(label, c)| {
            let c = *c;
            chip(
                format!("report-classification-{label}").into(),
                label,
                self.profile.branding.classification == c,
            )
            .on_click(cx.listener(move |this, _, _, cx| this.set_classification(c, cx)))
        });

        let form = v_flex()
            .w(px(340.))
            .flex_shrink_0()
            .gap_2()
            .p_3()
            .border_r_1()
            .border_color(line)
            .child(section_heading("LANGUAGE", muted))
            .child(h_flex().flex_wrap().gap_1().children(languages))
            .child(section_heading("SECTIONS", muted))
            .child(h_flex().flex_wrap().gap_1().children(sections))
            .child(section_heading("CLASSIFICATION", muted))
            .child(h_flex().flex_wrap().gap_1().children(marks));

        let rows = self.preview.sections.iter().map(|s| {
            h_flex()
                .gap_2()
                .py_1()
                .border_b_1()
                .border_color(line)
                .child(div().flex_1().child(s.title.clone()))
                .child(
                    div()
                        .text_color(muted)
                        .child(format!("{} blocks, {} rows", s.blocks, s.rows)),
                )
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
                    .child(self.preview.title.clone()),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(muted)
                    .child(self.preview.watermark.clone()),
            )
            .children(rows);

        h_flex()
            .id("reports-tab")
            .size_full()
            .text_sm()
            .text_color(ink)
            .bg(color(&t.surface))
            .child(form)
            .child(preview)
    }
}
