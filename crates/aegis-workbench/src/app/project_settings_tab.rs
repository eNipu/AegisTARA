//! Project settings and links to project-wide metadata.

use aegis_client::explorer::{ExplorerKey, Folder, Owner};
use aegis_client::i18n::Catalog;
use gpui::{
    Context, FocusHandle, InteractiveElement as _, IntoElement, ParentElement as _, Render,
    SharedString, StatefulInteractiveElement as _, Styled as _, WeakEntity, Window, div,
};
use gpui_component::button::Button;
use gpui_component::{ActiveTheme as _, StyledExt as _, v_flex};

use super::color;
use super::panels::dock_panel;
use super::widgets::breadcrumb_bar;
use super::workbench::Workbench;
use crate::theme::{Tokens, dark, light};

/// The project settings dock tab.
pub struct ProjectSettingsTab {
    focus_handle: FocusHandle,
    title: SharedString,
    project_name: SharedString,
    general: SharedString,
    description: SharedString,
    workbench: WeakEntity<Workbench>,
    light: Tokens,
    dark: Tokens,
}

dock_panel!(ProjectSettingsTab, "ProjectSettingsTab");

impl ProjectSettingsTab {
    pub(super) fn new(
        project_name: SharedString,
        catalog: &Catalog,
        workbench: WeakEntity<Workbench>,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            focus_handle: cx.focus_handle(),
            title: catalog.tr("cmd-show-settings").into(),
            project_name,
            general: catalog.tr("project-settings-general").into(),
            description: catalog.tr("project-settings-description").into(),
            workbench,
            light: light(),
            dark: dark(),
        }
    }

    pub(super) fn set_project_name(&mut self, name: SharedString, cx: &mut Context<Self>) {
        self.project_name = name;
        cx.notify();
    }
}

impl Render for ProjectSettingsTab {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = if cx.theme().is_dark() {
            &self.dark
        } else {
            &self.light
        };
        let crumbs = [self.project_name.clone(), self.title.clone()];
        v_flex()
            .size_full()
            .bg(color(&t.surface))
            .child(breadcrumb_bar(&crumbs, None, t))
            .child(
                div()
                    .id("project-settings-tab")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(
                        v_flex()
                            .items_start()
                            .gap_2()
                            .p_3()
                            .text_color(color(&t.ink))
                            .child(
                                div()
                                    .text_base()
                                    .font_semibold()
                                    .child(self.general.clone()),
                            )
                            .child(div().text_sm().child(self.project_name.clone()))
                            .child(
                                Button::new("project-settings-description")
                                    .label(self.description.clone())
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        if let Some(wb) = this.workbench.upgrade() {
                                            wb.update(cx, |w, cx| {
                                                w.open(
                                                    ExplorerKey::Folder(
                                                        Owner::Project,
                                                        Folder::ItemDefinition,
                                                    ),
                                                    window,
                                                    cx,
                                                );
                                            });
                                        }
                                    })),
                            ),
                    ),
            )
    }
}
