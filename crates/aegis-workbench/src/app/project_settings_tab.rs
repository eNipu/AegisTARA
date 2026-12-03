//! Project policies and links to their existing editors.

use std::rc::Rc;

use aegis_client::base::base_review;
use aegis_client::commands::Edit;
use aegis_client::explorer::{ExplorerKey, Folder, Owner};
use aegis_client::i18n::Catalog;
use aegis_client::report::ReportLanguage;
use aegis_client::templates::template_of;
use aegis_model::library::LibraryPack;
use aegis_model::{ElementKind, Methodology, Project, VisualPrefix};
use gpui::{
    AppContext as _, Context, Entity, FocusHandle, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, SharedString, StatefulInteractiveElement as _, Styled as _,
    WeakEntity, Window, div,
};
use gpui_component::button::Button;
use gpui_component::input::{Input, InputState};
use gpui_component::{ActiveTheme as _, StyledExt as _, v_flex};

use super::color;
use super::panels::dock_panel;
use super::widgets::{breadcrumb_bar, section_heading};
use super::workbench::Workbench;
use crate::theme::{Tokens, dark, light};

const DESCRIPTION: ExplorerKey = ExplorerKey::Folder(Owner::Project, Folder::ItemDefinition);

/// The project settings dock tab.
pub struct ProjectSettingsTab {
    focus_handle: FocusHandle,
    title: SharedString,
    project_name: SharedString,
    catalog: Rc<Catalog>,
    languages: Option<Entity<InputState>>,
    workbench: WeakEntity<Workbench>,
    light: Tokens,
    dark: Tokens,
}

dock_panel!(ProjectSettingsTab, "ProjectSettingsTab");

impl ProjectSettingsTab {
    pub(super) fn new(
        project_name: SharedString,
        catalog: Rc<Catalog>,
        workbench: WeakEntity<Workbench>,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            focus_handle: cx.focus_handle(),
            title: catalog.tr("cmd-show-settings").into(),
            project_name,
            catalog,
            languages: None,
            workbench,
            light: light(),
            dark: dark(),
        }
    }

    pub(super) fn set_project_name(&mut self, name: SharedString, cx: &mut Context<Self>) {
        self.project_name = name;
        cx.notify();
    }

    fn edit_languages(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Ok(value) = self
            .workbench
            .read_with(cx, |wb, _| language_tags(wb.workspace().project()))
        else {
            return;
        };
        let input = cx.new(|cx| {
            let mut input = InputState::new(window, cx)
                .placeholder(self.catalog.tr("project-settings-language-hint"));
            input.set_value(value, window, cx);
            input
        });
        input.update(cx, |input, cx| input.focus(window, cx));
        self.languages = Some(input);
        cx.notify();
    }

    fn save_languages(&mut self, cx: &mut Context<Self>) {
        let Some(input) = &self.languages else { return };
        let value = input.read(cx).value();
        let langs = if value.trim().is_empty() {
            Vec::new()
        } else {
            value.split(',').map(str::to_owned).collect()
        };
        let workbench = self.workbench.clone();
        let tab = cx.weak_entity();
        cx.defer(move |cx| {
            if let Some(wb) = workbench.upgrade()
                && wb.update(cx, |w, cx| {
                    w.apply_edit(&Edit::SetProjectLanguages { langs }, cx)
                })
                && let Some(tab) = tab.upgrade()
            {
                tab.update(cx, |t, cx| {
                    t.languages = None;
                    cx.notify();
                });
            }
        });
    }

    fn action(
        &self,
        id: &'static str,
        label: &str,
        action: impl Fn(&mut Workbench, &mut Window, &mut Context<Workbench>) + 'static,
        cx: &Context<Self>,
    ) -> Button {
        Button::new(id)
            .label(self.catalog.tr(label))
            .on_click(cx.listener(move |this, _, window, cx| {
                if let Some(wb) = this.workbench.upgrade() {
                    wb.update(cx, |w, cx| action(w, window, cx));
                }
            }))
    }
}

fn language_tags(project: &Project) -> String {
    project
        .languages()
        .iter()
        .map(AsRef::as_ref)
        .collect::<Vec<&str>>()
        .join(", ")
}

fn present<'a>(value: &'a str, missing: &'a str) -> &'a str {
    if value.trim().is_empty() {
        missing
    } else {
        value
    }
}

fn methodology_rows(m: &Methodology, lang: &str, missing: &str) -> Vec<String> {
    let feasibility: Vec<_> = m
        .feasibility_levels()
        .map(|(level, _, label)| {
            (
                level,
                m.feasibility_level_label_for_lang(level, lang)
                    .unwrap_or(label),
            )
        })
        .collect();
    let mut rows = vec![
        format!(
            "{} · {}",
            m.feasibility_label_for_lang(lang),
            feasibility
                .iter()
                .map(|(_, label)| *label)
                .collect::<Vec<_>>()
                .join(" / ")
        ),
        m.risk_levels()
            .map(|(level, _, label)| m.risk_level_label_for_lang(level, lang).unwrap_or(label))
            .collect::<Vec<_>>()
            .join(" / "),
    ];
    for category in m.impact_categories() {
        rows.push(
            m.impact_category_label_for_lang(category, lang)
                .unwrap_or(missing)
                .to_owned(),
        );
        for impact in m.levels(category) {
            let label = m
                .level_label_for_lang(category, impact, lang)
                .unwrap_or(missing);
            let cells = feasibility
                .iter()
                .map(|&(level, column)| {
                    let risk = m
                        .risk_for(category, impact, level)
                        .and_then(|risk| m.risk_level_label_for_lang(risk, lang))
                        .unwrap_or(missing);
                    format!("{column} → {risk}")
                })
                .collect::<Vec<_>>()
                .join(" · ");
            rows.push(format!("{label} · {cells}"));
        }
    }
    rows
}

fn catalogue_rows(project: &Project, library: &LibraryPack, c: &Catalog) -> Vec<String> {
    let installed = library.pack_version();
    let mut rows = vec![c.tr_with(
        "project-settings-installed",
        &[("pack", library.id()), ("version", installed)],
    )];
    rows.extend(project.elements(ElementKind::System).map(|(id, system)| {
        let name = system.name();
        let Some((template, version)) = template_of(project, id) else {
            return c.tr_with("project-settings-no-template", &[("system", name)]);
        };
        let pin = format!("{name} · {template} @ {version}");
        match base_review(project, library, id) {
            Ok(Some(review)) => format!(
                "{pin} · {}",
                c.tr_with("project-settings-update", &[("version", &review.to)],)
            ),
            Ok(None) => pin,
            Err(_) => format!("{pin} · {}", c.tr("project-settings-review-unavailable")),
        }
    }));
    rows
}

fn prefixes() -> String {
    use VisualPrefix as P;
    [
        P::Asset,
        P::Damage,
        P::Threat,
        P::Tree,
        P::Fragment,
        P::Control,
        P::Goal,
        P::Condition,
        P::Assumption,
        P::Claim,
        P::Party,
        P::Component,
        P::Interface,
        P::DataFlow,
        P::TrustBoundary,
        P::SharedStep,
    ]
    .into_iter()
    .map(P::as_str)
    .chain(ElementKind::ALL.iter().map(|kind| kind.prefix()))
    .collect::<Vec<_>>()
    .join(", ")
}

fn report_language(c: &Catalog, language: ReportLanguage) -> String {
    c.tr(match language {
        ReportLanguage::English => "report-language-en",
        ReportLanguage::Japanese => "report-language-ja",
        ReportLanguage::Bilingual => "report-language-bilingual",
    })
}

fn section(c: &Catalog, title: &str, rows: Vec<String>, t: &Tokens) -> gpui::Div {
    v_flex()
        .w_full()
        .gap_1()
        .items_start()
        .child(section_heading(c.tr(title), color(&t.ink)))
        .children(
            rows.into_iter()
                .map(|row| div().w_full().text_sm().child(row)),
        )
}

impl Render for ProjectSettingsTab {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = if cx.theme().is_dark() {
            &self.dark
        } else {
            &self.light
        };
        let c = &self.catalog;
        let crumbs = [self.project_name.clone(), self.title.clone()];
        let body = self.workbench.upgrade().map(|entity| {
            let wb = entity.read(cx);
            let project = wb.workspace().project();
            let m = project.methodology();
            let hosted = wb.hosted.is_some();
            let editable = wb.read_only().is_none();
            let missing = c.tr("project-settings-unrecorded");
            let field = |key: &str, value: &str| c.tr_with(key, &[("value", value)]);
            let profile = wb.default_report_profile();
            let language = report_language(c, profile.language);
            let branding = &profile.branding;
            let source = if wb
                .settings
                .report_profiles
                .iter()
                .any(|p| p.name == wb.settings.report_profile_name)
            {
                "project-settings-workstation"
            } else {
                "project-settings-builtin"
            };
            let mut cover = vec![
                field(source, present(&profile.name, &missing)),
                field("project-settings-report-language", &language),
                field(
                    "project-settings-classification",
                    &branding.classification.label(c),
                ),
                field(
                    "project-settings-document-id",
                    present(&branding.document_id, &missing),
                ),
                field(
                    "project-settings-approvers",
                    present(&branding.approvers.join(", "), &missing),
                ),
                field(
                    "project-settings-logo",
                    &c.tr(if branding.logo.is_some() {
                        "project-settings-logo-set"
                    } else {
                        "project-settings-unrecorded"
                    }),
                ),
            ];
            if branding.revisions.is_empty() {
                cover.push(field("project-settings-revision", &missing));
            }
            cover.extend(branding.revisions.iter().map(|r| {
                field(
                    "project-settings-revision",
                    &format!(
                        "{} · {} · {}",
                        present(&r.revision, &missing),
                        present(&r.date, &missing),
                        present(&r.description, &missing)
                    ),
                )
            }));
            let lang = c.language().code();
            let mut methodology = vec![
                format!("{} · {} @ {}", m.label_for_lang(lang), m.key(), m.version()),
                field("project-settings-digest", m.pack_digest()),
                field(
                    "project-settings-pin",
                    project.methodology_pin().unwrap_or(&missing),
                ),
                c.tr("project-settings-no-cal"),
                c.tr("project-settings-matrix"),
            ];
            methodology.extend(methodology_rows(m, lang, &missing));
            let (general, members) = if hosted {
                let management =
                    |w: &mut Workbench, window: &mut Window, cx: &mut Context<Workbench>| {
                        w.run("project-management", window, cx);
                    };
                (
                    Some(self.action(
                        "settings-rename",
                        "app-settings-rename-project",
                        management,
                        cx,
                    )),
                    Some(self.action(
                        "settings-members",
                        "project-settings-members",
                        management,
                        cx,
                    )),
                )
            } else {
                (None, None)
            };
            let tags = language_tags(project);
            let language_editor = if !editable {
                div()
            } else if let Some(input) = &self.languages {
                v_flex()
                    .w_full()
                    .gap_1()
                    .items_start()
                    .child(Input::new(input))
                    .child(
                        Button::new("settings-save-languages")
                            .label(c.tr("project-settings-save-languages"))
                            .on_click(cx.listener(|this, _, _, cx| this.save_languages(cx))),
                    )
                    .child(
                        Button::new("settings-cancel-languages")
                            .label(c.tr("app-settings-cancel"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.languages = None;
                                cx.notify();
                            })),
                    )
            } else {
                div().child(
                    Button::new("settings-edit-languages")
                        .label(c.tr("project-settings-edit-languages"))
                        .on_click(
                            cx.listener(|this, _, window, cx| this.edit_languages(window, cx)),
                        ),
                )
            };
            let general = section(
                c,
                "project-settings-general",
                vec![
                    wb.project_name().to_owned(),
                    field("project-settings-unrecorded-fields", &missing),
                ],
                t,
            )
            .child(self.action(
                "settings-description",
                "project-settings-description",
                |w, window, cx| w.open(DESCRIPTION, window, cx),
                cx,
            ))
            .children(general);
            let identifiers = vec![
                prefixes(),
                field(
                    "project-settings-width",
                    &[
                        VisualPrefix::Threat.format(0),
                        VisualPrefix::Damage.format(0),
                        VisualPrefix::Control.format(0),
                    ]
                    .join(", "),
                ),
            ];
            let languages = vec![
                field(
                    "project-settings-content-languages",
                    present(&tags, &c.tr("project-settings-single-language")),
                ),
                field("project-settings-report-language", &language),
            ];
            let access = (!hosted).then(|| c.tr("project-settings-local-access"));
            let risk = vec![
                c.tr("project-settings-claims"),
                c.tr("project-settings-no-acceptance"),
            ];
            let checks = vec![
                c.tr("project-settings-severities"),
                c.tr("project-settings-no-overrides"),
            ];
            let problems = self.action(
                "settings-problems",
                "explorer-problems",
                Workbench::open_bottom_problems,
                cx,
            );
            let reports = self.action(
                "settings-reports",
                "cmd-show-reports",
                |w, window, cx| w.run("show-reports", window, cx),
                cx,
            );
            v_flex().gap_4().p_3().text_color(color(&t.ink)).children([
                general,
                section(c, "project-settings-methodology", methodology, t),
                section(c, "project-settings-risk", risk, t),
                section(c, "project-settings-identifiers", identifiers, t),
                section(c, "project-settings-languages", languages, t).child(language_editor),
                section(
                    c,
                    "project-settings-library",
                    catalogue_rows(project, wb.library(), c),
                    t,
                ),
                section(
                    c,
                    "project-settings-members",
                    access.into_iter().collect(),
                    t,
                )
                .children(members),
                section(c, "project-settings-checks", checks, t).child(problems),
                section(c, "project-settings-reports", cover, t).child(reports),
            ])
        });
        v_flex()
            .size_full()
            .bg(color(&t.surface))
            .child(breadcrumb_bar(&crumbs, None, t))
            .child(
                div()
                    .id("project-settings-tab")
                    .track_focus(&self.focus_handle)
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .children(body),
            )
    }
}
