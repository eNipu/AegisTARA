//! Project policies and links to their existing editors.

use std::rc::Rc;

use aegis_client::base::base_review;
use aegis_client::commands::Edit;
use aegis_client::explorer::{ExplorerKey, Folder, Owner};
use aegis_client::i18n::Catalog;
use aegis_client::risk_matrix::{RiskMatrix, risk_matrices};
use aegis_client::templates::template_of;
use aegis_model::library::LibraryPack;
use aegis_model::{ElementKind, Project, VisualPrefix};
use gpui::{
    App, AppContext as _, Context, Entity, FocusHandle, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, SharedString, StatefulInteractiveElement as _, Styled as _,
    WeakEntity, Window, div, px,
};
use gpui_component::button::Button;
use gpui_component::input::{Input, InputState};
use gpui_component::{ActiveTheme as _, StyledExt as _, h_flex, v_flex};

use super::color;
use super::panels::dock_panel;
use super::widgets::{
    HoldsKeyboard as _, breadcrumb_bar, pill_box, said, section_heading, tone_pill_colors,
};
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

    /// The risk matrices of the methodology, drawn below its section.
    #[must_use]
    pub fn matrices(&self, cx: &App) -> Vec<RiskMatrix> {
        self.workbench.upgrade().map_or_else(Vec::new, |wb| {
            risk_matrices(
                wb.read(cx).workspace().project().methodology(),
                self.catalog.language().code(),
            )
        })
    }

    /// The nine titled sections and display rows `render` draws.
    #[must_use]
    pub fn sections(&self, cx: &App) -> Vec<(String, Vec<String>)> {
        let Some(entity) = self.workbench.upgrade() else {
            return Vec::new();
        };
        let wb = entity.read(cx);
        let c = &self.catalog;
        let project = wb.workspace().project();
        let m = project.methodology();
        let hosted = wb.hosted.is_some();
        let missing = c.tr("project-settings-unrecorded");
        let field = |key: &str, value: &str| c.tr_with(key, &[("value", value)]);
        let profile = wb.default_report_profile();
        let langs = [
            "report-language-en",
            "report-language-ja",
            "report-language-bilingual",
        ];
        let language = c.tr(langs[profile.language as usize]);
        let s = &wb.settings;
        let named = s
            .report_profiles
            .iter()
            .any(|p| p.name == s.report_profile_name);
        let source = ["project-settings-builtin", "project-settings-workstation"][named as usize];
        let b = &profile.branding;
        let has_logo = b.logo.is_some() as usize;
        let logo = ["project-settings-unrecorded", "item-integration-yes"][has_logo];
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
        let pack = c.tr_with(
            "project-settings-pack",
            &[("name", m.label_for_lang(lang)), ("version", m.version())],
        );
        // The first characters are enough to compare two projects by eye.
        let pin = project.methodology_pin().map(|pin| {
            let digest = pin.trim_start_matches("sha256:");
            digest.chars().take(12).collect::<String>()
        });
        let methodology = vec![
            pack,
            field("project-settings-pin", pin.as_deref().unwrap_or(&missing)),
        ];
        let general_rows = vec![wb.project_name().to_owned()];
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
        let risk = vec![c.tr("project-settings-claims")];
        let checks = vec![c.tr("project-settings-severities")];
        let access = (!hosted).then(|| c.tr("project-settings-local-access"));
        let member_rows: Vec<String> = access.into_iter().collect();
        let library_rows = catalogue_rows(project, wb.library(), c);
        vec![
            (c.tr("project-settings-general"), general_rows),
            (c.tr("project-settings-methodology"), methodology),
            (c.tr("project-settings-risk"), risk),
            (c.tr("project-settings-identifiers"), identifiers),
            (c.tr("project-settings-languages"), languages),
            (c.tr("project-settings-library"), library_rows),
            (c.tr("project-settings-members"), member_rows),
            (c.tr("project-settings-checks"), checks),
            (c.tr("project-settings-reports"), cover),
        ]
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

/// One risk matrix: impact down, feasibility across, the risk in the cells.
fn matrix(m: &RiskMatrix, t: &Tokens, is_dark: bool) -> gpui::Div {
    let (line, muted) = (color(&t.line), color(&t.ink_muted));
    let cell = || div().flex_1().min_w_0().px_1().py_0p5();
    let head = h_flex()
        .w_full()
        .child(
            div()
                .w(px(130.))
                .flex_shrink_0()
                .text_color(muted)
                .child(said(m.axis.clone())),
        )
        .children(
            m.columns
                .iter()
                .map(|label| cell().text_color(muted).child(said(label.clone()))),
        );
    let rows = m.rows.iter().map(|(impact, cells)| {
        h_flex()
            .w_full()
            .border_t_1()
            .border_color(line)
            .child(
                div()
                    .w(px(130.))
                    .flex_shrink_0()
                    .child(said(impact.clone())),
            )
            .children(cells.iter().map(|(label, tone)| {
                let (bg, fg) = tone_pill_colors(*tone, is_dark, t);
                cell().child(pill_box(bg, fg).text_center().child(said(label.clone())))
            }))
    });
    v_flex()
        .w_full()
        .max_w(px(720.))
        .text_xs()
        .pt_2()
        .gap_1()
        .child(
            div()
                .font_semibold()
                .child(said(m.categories.join(" \u{b7} "))),
        )
        .child(head)
        .children(rows)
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

fn section(title: String, rows: Vec<String>, t: &Tokens) -> gpui::Div {
    v_flex()
        .w_full()
        .gap_1()
        .items_start()
        .child(section_heading(title, color(&t.ink)))
        .children(
            rows.into_iter()
                .map(|row| div().w_full().text_sm().child(said(row))),
        )
}

impl Render for ProjectSettingsTab {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let is_dark = cx.theme().is_dark();
        let t = if is_dark { &self.dark } else { &self.light };
        let crumbs = [self.project_name.clone(), self.title.clone()];
        let wb = self.workbench.upgrade();
        let hosted = wb.as_ref().is_some_and(|e| e.read(cx).hosted.is_some());
        let editable = wb
            .as_ref()
            .is_some_and(|e| e.read(cx).read_only().is_none());
        let host =
            |id: &'static str, key: &'static str| hosted.then(|| self.action(id, key, manage, cx));
        let obp = Workbench::open_bottom_problems;
        let mut desc = Some(self.action("desc", "project-settings-description", open_desc, cx));
        let mut reps = Some(self.action("settings-reports", "cmd-show-reports", show_reports, cx));
        let mut rename = host("rename", "app-settings-rename-project");
        let mut members = host("members", "project-settings-members");
        let mut panels = Vec::new();
        for (i, (title, rows)) in self.sections(cx).into_iter().enumerate() {
            let panel = section(title, rows, t);
            panels.push(match i {
                0 => panel.children(desc.take()).children(rename.take()),
                1 => panel.children(self.matrices(cx).iter().map(|m| matrix(m, t, is_dark))),
                4 => panel.child(self.language_editor(editable, cx)),
                6 => panel.children(members.take()),
                7 => panel.child(self.action("settings-problems", "explorer-problems", obp, cx)),
                8 => panel.children(reps.take()),
                _ => panel,
            });
        }
        let ink = color(&t.ink);
        let wrap = v_flex().gap_4().p_3().text_color(ink);
        let body = (!panels.is_empty()).then(|| wrap.children(panels));
        v_flex()
            .size_full()
            .bg(color(&t.surface))
            .child(breadcrumb_bar(&crumbs, None, t))
            .child(
                div()
                    .id("project-settings-tab")
                    .holds_keyboard(&self.focus_handle)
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

fn manage(w: &mut Workbench, window: &mut Window, cx: &mut Context<Workbench>) {
    w.run("project-management", window, cx);
}

fn show_reports(w: &mut Workbench, window: &mut Window, cx: &mut Context<Workbench>) {
    w.run("show-reports", window, cx);
}
