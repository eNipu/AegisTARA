//! Management summary tab (`155-management-summary`, RPT-09): the report's
//! executive summary on screen. The blocks come from
//! `aegis_client::report::preview`, so the screen and the report agree.

use aegis_client::report::doc::{Block, Style};
use gpui::{
    AnyElement, Context, FocusHandle, InteractiveElement as _, IntoElement, ParentElement as _,
    Render, SharedString, StatefulInteractiveElement as _, Styled as _, Window, div,
};
use gpui_component::{ActiveTheme as _, StyledExt as _, h_flex, v_flex};

use super::color;
use super::panels::dock_panel;
use super::widgets::{HoldsKeyboard as _, breadcrumb_bar, said};
use crate::theme::{Tokens, dark, light};

/// The executive summary, read only.
pub struct SummaryTab {
    focus_handle: FocusHandle,
    title: SharedString,
    project_name: SharedString,
    blocks: Vec<Block>,
    light: Tokens,
    dark: Tokens,
}

dock_panel!(SummaryTab, "SummaryTab");

impl SummaryTab {
    /// Builds the tab showing `blocks`.
    pub fn new(
        title: SharedString,
        project_name: SharedString,
        blocks: Vec<Block>,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            focus_handle: cx.focus_handle(),
            title,
            project_name,
            blocks,
            light: light(),
            dark: dark(),
        }
    }

    /// Replaces the summary after the project changed.
    pub fn set_blocks(
        &mut self,
        project_name: SharedString,
        blocks: Vec<Block>,
        cx: &mut Context<Self>,
    ) {
        self.project_name = project_name;
        self.blocks = blocks;
        cx.notify();
    }

    /// What is shown.
    #[must_use]
    pub fn blocks(&self) -> &[Block] {
        &self.blocks
    }
}

fn draw(block: &Block, t: &Tokens) -> Option<AnyElement> {
    let muted = color(&t.ink_muted);
    let row = |cells: &[String]| {
        h_flex().w_full().items_start().gap_2().py_1().children(
            cells
                .iter()
                .map(|c| div().flex_1().min_w_0().text_xs().child(said(c.clone()))),
        )
    };
    Some(match block {
        Block::Heading(_, text) => div()
            .pt_2()
            .text_sm()
            .font_semibold()
            .child(said(text.clone()))
            .into_any_element(),
        Block::Paragraph(text, style) => {
            let p = div().text_xs().child(said(text.clone()));
            match style {
                Style::Muted => p.text_color(muted),
                Style::Draft => p.font_semibold(),
                Style::Normal => p,
            }
            .into_any_element()
        }
        Block::Table { headers, rows } => v_flex()
            .child(
                row(headers)
                    .font_semibold()
                    .text_color(muted)
                    .border_b_1()
                    .border_color(color(&t.line_strong)),
            )
            .children(
                rows.iter()
                    .map(|r| row(r).border_b_1().border_color(color(&t.line))),
            )
            .into_any_element(),
        // The executive summary holds no drawings or outlines.
        _ => return None,
    })
}

impl Render for SummaryTab {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = if cx.theme().is_dark() {
            &self.dark
        } else {
            &self.light
        }
        .clone();
        let crumbs = [self.project_name.clone(), self.title.clone()];
        v_flex()
            .id("summary-tab")
            .holds_keyboard(&self.focus_handle)
            .size_full()
            .bg(color(&t.sidebar))
            .text_color(color(&t.ink))
            .child(breadcrumb_bar(&crumbs, None, &t))
            .child(
                div()
                    .id("summary-body")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px_4()
                    .py_2()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .children(self.blocks.iter().filter_map(|b| draw(b, &t))),
            )
    }
}
