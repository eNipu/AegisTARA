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
use gpui_component::{ActiveTheme as _, v_flex};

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

    fn edit_langs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(wb) = self.workbench.upgrade() else {
            return;
        };
        let value = language_tags(wb.read(cx).workspace().project());
        let input = cx.new(|cx| {
            let mut input = InputState::new(window, cx);
            input.set_value(value, window, cx);
            input
        });
        input.update(cx, |input, cx| input.focus(window, cx));
        self.languages = Some(input);
        cx.notify();
    }

    fn save_langs(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(input) = &self.languages else { return };
        let value = input.read(cx).value();
        let langs = if value.trim().is_empty() {
            Vec::new()
        } else {
            value.split(',').map(str::to_owned).collect()
        };
        let workbench = self.workbench.clone();
        let tab = cx.weak_entity();
        let edit = Edit::SetProjectLanguages { langs };
        cx.defer(move |cx| {
            if let Some(wb) = workbench.upgrade()
                && wb.update(cx, |w, cx| w.apply_edit(&edit, cx))
                && let Some(tab) = tab.upgrade()
            {
                tab.update(cx, |t, cx| {
                    t.languages = None;
                    cx.notify();
                });
            }
        });
    }

    fn clear_langs(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        self.languages = None;
        cx.notify();
    }

    fn button(
        &self,
        id: &'static str,
        label: &str,
        on_click: fn(&mut Self, &mut Window, &mut Context<Self>),
        cx: &Context<Self>,
    ) -> Button {
        Button::new(id)
            .label(self.catalog.tr(label))
            .on_click(cx.listener(move |this, _, window, cx| on_click(this, window, cx)))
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

    fn language_editor(&self, editable: bool, cx: &mut Context<Self>) -> gpui::Div {
        if !editable {
            return div();
        }
        if let Some(input) = &self.languages {
            v_flex()
                .w_full()
                .gap_1()
                .items_start()
                .child(Input::new(input))
                .child(self.button("save", "cmd-save", Self::save_langs, cx))
                .child(self.button("cancel", "app-settings-cancel", Self::clear_langs, cx))
        } else {
            div().child(self.button(
                "edit",
                "project-settings-edit-languages",
                Self::edit_langs,
                cx,
            ))
        }
    }
}

fn language_tags(project: &Project) -> String {
    project.languages().join(", ")
}

fn present<'a>(value: &'a str, missing: &'a str) -> &'a str {
    if value.trim().is_empty() {
        missing
    } else {
        value
    }
}

fn methodology_rows(m: &Methodology, lang: &str, missing: &str) -> Vec<String> {
    let feas: Vec<_> = m
        .feasibility_levels()
        .map(|(l, _, d)| (l, m.feasibility_level_label_for_lang(l, lang).unwrap_or(d)))
        .collect();
    let mut rows = vec![
        format!(
            "{} · {}",
            m.feasibility_label_for_lang(lang),
            feas.iter().map(|(_, l)| *l).collect::<Vec<_>>().join(" / ")
        ),
        m.risk_levels()
            .map(|(level, _, d)| m.risk_level_label_for_lang(level, lang).unwrap_or(d))
            .collect::<Vec<_>>()
            .join(" / "),
    ];
    for category in m.impact_categories() {
        let cat = m
            .impact_category_label_for_lang(category, lang)
            .unwrap_or(missing);
        for (i, impact) in m.levels(category).enumerate() {
            let level = m
                .level_label_for_lang(category, impact, lang)
                .unwrap_or(missing);
            let cells = feas
                .iter()
                .map(|&(f, col)| {
                    let risk = m
                        .risk_for(category, impact, f)
                        .and_then(|r| m.risk_level_label_for_lang(r, lang))
                        .unwrap_or(missing);
                    format!("{col}→{risk}")
                })
                .collect::<Vec<_>>()
                .join(" ");
            let head = if i == 0 { cat } else { "" };
            let sep = if i == 0 { " · " } else { "" };
            rows.push(format!("{head}{sep}{level}: {cells}"));
        }
    }
    rows
}

fn catalogue_rows(project: &Project, library: &LibraryPack, c: &Catalog) -> Vec<String> {
    let mut rows = vec![c.tr_with(
        "project-settings-installed",
        &[("pack", library.id()), ("version", library.pack_version())],
    )];
    rows.extend(project.elements(ElementKind::System).map(|(id, system)| {
        let name = system.name();
        let pin = template_of(project, id)
            .map(|(t, v)| format!("{name} · {t} @ {v}"))
            .unwrap_or_else(|| c.tr_with("project-settings-no-template", &[("system", name)]));
        match base_review(project, library, id) {
            Ok(Some(review)) => format!(
                "{pin} · {}",
                c.tr_with("project-settings-update", &[("version", &review.to)])
            ),
            _ => pin,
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
            let language = c.tr(match profile.language {
                ReportLanguage::English => "report-language-en",
                ReportLanguage::Japanese => "report-language-ja",
                ReportLanguage::Bilingual => "report-language-bilingual",
            });
            let s = &wb.settings;
            let n = &s.report_profile_name;
            let named = s.report_profiles.iter().any(|p| p.name == *n);
            let source = if named {
                "project-settings-workstation"
            } else {
                "project-settings-builtin"
            };
            let b = &profile.branding;
            let logo = if b.logo.is_some() {
                "item-integration-yes"
            } else {
                "project-settings-unrecorded"
            };
            let class = b.classification.label(c);
            let doc = present(&b.document_id, &missing);
            let approvers = b.approvers.join(", ");
            let appr = present(&approvers, &missing);
            let mut cover = vec![
                field(source, present(&profile.name, &missing)),
                field("project-settings-report-language", &language),
                field("project-settings-classification", &class),
                field("project-settings-document-id", doc),
                field("project-settings-approvers", appr),
                field("project-settings-logo", &c.tr(logo)),
            ];
            if b.revisions.is_empty() {
                cover.push(field("project-settings-revision", &missing));
            } else {
                cover.extend(b.revisions.iter().map(|r| {
                    let v = format!(
                        "{} · {} · {}",
                        present(&r.revision, &missing),
                        present(&r.date, &missing),
                        present(&r.description, &missing)
                    );
                    field("project-settings-revision", &v)
                }));
            }
            let lang = c.language().code();
            let pack = format!(
                "{} · {} @ {} · {}",
                m.label_for_lang(lang),
                m.key(),
                m.version(),
                m.pack_digest()
            );
            let pin = project.methodology_pin().unwrap_or(&missing);
            let mut methodology = vec![pack, field("project-settings-pin", pin)];
            methodology.push(c.tr("project-settings-no-cal"));
            methodology.extend(methodology_rows(m, lang, &missing));
            let management =
                |w: &mut Workbench, window: &mut Window, cx: &mut Context<Workbench>| {
                    w.run("project-management", window, cx);
                };
            let host = |id: &'static str, key: &'static str| {
                hosted.then(|| self.action(id, key, management, cx))
            };
            let rename = host("rename", "app-settings-rename-project");
            let members = host("members", "project-settings-members");
            let mut general_rows = vec![wb.project_name().to_owned()];
            general_rows.push(field("project-settings-unrecorded-fields", &missing));
            let general = section(c, "project-settings-general", general_rows, t)
                .child(self.action("desc", "project-settings-description", open_desc, cx))
                .children(rename);
            use VisualPrefix as P;
            let e = [P::Threat, P::Damage, P::Control];
            let examples = e.iter().map(|p| p.format(0)).collect::<Vec<_>>().join(", ");
            let width = field("project-settings-width", &examples);
            let identifiers = vec![prefixes(), width];
            let tags = language_tags(project);
            let single = c.tr("project-settings-single-language");
            let cl = present(&tags, &single);
            let languages = vec![
                field("project-settings-content-languages", cl),
                field("project-settings-report-language", &language),
            ];
            let risk = vec![
                c.tr("project-settings-claims"),
                c.tr("project-settings-no-acceptance"),
            ];
            let checks = vec![
                c.tr("project-settings-severities"),
                c.tr("project-settings-no-overrides"),
            ];
            let access = (!hosted).then(|| c.tr("project-settings-local-access"));
            let member_rows = access.into_iter().collect();
            let library_rows = catalogue_rows(project, wb.library(), c);
            let obp = Workbench::open_bottom_problems;
            let problems = self.action("settings-problems", "explorer-problems", obp, cx);
            let reports = self.action("settings-reports", "cmd-show-reports", show_reports, cx);
            v_flex().gap_4().p_3().text_color(color(&t.ink)).children([
                general,
                section(c, "project-settings-methodology", methodology, t),
                section(c, "project-settings-risk", risk, t),
                section(c, "project-settings-identifiers", identifiers, t),
                section(c, "project-settings-languages", languages, t)
                    .child(self.language_editor(editable, cx)),
                section(c, "project-settings-library", library_rows, t),
                section(c, "project-settings-members", member_rows, t).children(members),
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

fn open_desc(w: &mut Workbench, window: &mut Window, cx: &mut Context<Workbench>) {
    w.open(DESCRIPTION, window, cx);
}

fn show_reports(w: &mut Workbench, window: &mut Window, cx: &mut Context<Workbench>) {
    w.run("show-reports", window, cx);
}
