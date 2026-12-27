//! Slotted live operational status bar, dismissible notice strip, and v3 top bar
//! chrome for [`Workbench`](super::workbench::Workbench).
//!
//! Every risk count, diagnostic total, and attacker-profile exclusion count comes
//! directly from `aegis-client` (`overview` and `attacker_profile_view`).

use aegis_client::attacker_profile::attacker_profile_view;
use aegis_client::command_table::shortcut_label;
use aegis_client::i18n::Catalog;
use aegis_client::pages::overview_words;
use aegis_client::systems::SystemView;
use aegis_client::table::Tone;
use aegis_client::workspace::Workspace;
use gpui::prelude::FluentBuilder as _;
use gpui::{
    Context, Div, InteractiveElement as _, ParentElement as _, SharedString, Stateful,
    StatefulInteractiveElement as _, Styled as _, div, px,
};
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::tooltip::Tooltip;
use gpui_component::{ActiveTheme as _, Icon, IconName, Sizable as _, StyledExt as _, h_flex};

use super::color;
use super::widgets::{Pressable as _, bar_sep, hazard_pill, pill_box, said, tone_pill_colors};
use super::workbench::{ATTACKER_PROFILE, Workbench};
use crate::theme::Tokens;

/// Active grid telemetry reported by the focused [`TableTab`](super::table_tab::TableTab).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TableTelemetry {
    /// Number of selected rows in the active grid.
    pub selected_rows: usize,
    /// Number of rows currently visible after column filters.
    pub shown_rows: usize,
    /// Total number of rows before column filters.
    pub total_rows: usize,
    /// Whether any column filter is active.
    pub filtered: bool,
}

/// One clickable residual-risk bucket displayed in the status bar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RiskPill {
    /// Methodology label for this risk level (e.g. `"High"`).
    pub label: String,
    /// Current threat count at this residual risk level.
    pub count: usize,
    /// Signed change since the previous snapshot (`0` when unchanged).
    pub delta: isize,
    /// Color bucket from `aegis-client`.
    pub tone: Tone,
}

/// Pure, inspectable view model for the lower operational status bar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StatusSnapshot {
    /// Workspace location / save state summary (left slot).
    pub location: String,
    /// Active methodology label.
    pub methodology: String,
    /// Whether the workspace has unsaved edits or an open cell draft.
    pub unsaved: bool,
    /// Persistent read-only reason, if editing is disabled (never hidden by notes).
    pub read_only: Option<String>,
    /// Number of steps/threats excluded by a non-default attacker profile (`0` when default).
    pub attacker_excluded: usize,
    /// True when the attacker profile differs from the default even if 0 items are currently excluded.
    pub attacker_filtered: bool,
    /// Keyboard pick-up guidance while moving a component.
    pub picked_hint: Option<String>,
    /// Residual risk distribution pills (highest first, omitting unrated unless non-empty).
    pub risk_pills: Vec<RiskPill>,
    /// Linter error count.
    pub errors: usize,
    /// Linter warning count.
    pub warnings: usize,
    /// Active table row selection and filter counts, if a table tab is focused.
    pub table: Option<TableTelemetry>,
    /// Active attack-tree zoom percentage (`100` for 1:1), if a tree tab is focused.
    pub tree_zoom: Option<u32>,
}

impl StatusSnapshot {
    /// Builds a live status snapshot from `workspace` and workbench UI state.
    #[must_use]
    #[allow(clippy::too_many_arguments)]
    pub fn build(
        workspace: &Workspace,
        catalog: &Catalog,
        folder_label: Option<String>,
        unsaved: bool,
        read_only: Option<String>,
        picked_hint: Option<String>,
        table: Option<TableTelemetry>,
        tree_zoom: Option<u32>,
        previous_risks: &[RiskPill],
    ) -> Self {
        Self::counted(workspace, catalog).with_window(
            catalog,
            folder_label,
            unsaved,
            read_only,
            picked_hint,
            table,
            tree_zoom,
            previous_risks,
        )
    }

    /// What the project alone decides: the risks, the problems and the
    /// attacker filter. Time O(project size), so the window keeps it for as
    /// long as the project does not change.
    pub(super) fn counted(workspace: &Workspace, catalog: &Catalog) -> Self {
        let ov = overview_words(workspace, &SystemView::all(), catalog);
        let ap = attacker_profile_view(workspace, catalog);
        let pill = |c: aegis_client::pages::Count| RiskPill {
            label: c.label,
            count: c.count,
            delta: 0,
            tone: c.tone,
        };
        let shown = |c: &aegis_client::pages::Count| c.tone != Tone::Unrated || c.count > 0;
        Self {
            location: String::new(),
            methodology: workspace.project().methodology().label().to_owned(),
            unsaved: false,
            read_only: None,
            attacker_excluded: ap.excluded_total,
            attacker_filtered: !ap.is_default,
            picked_hint: None,
            risk_pills: ov.residual.into_iter().filter(shown).map(pill).collect(),
            errors: ov.errors,
            warnings: ov.warnings,
            table: None,
            tree_zoom: None,
        }
    }

    /// These counts in the window as it is now.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn with_window(
        mut self,
        catalog: &Catalog,
        folder_label: Option<String>,
        unsaved: bool,
        read_only: Option<String>,
        picked_hint: Option<String>,
        table: Option<TableTelemetry>,
        tree_zoom: Option<u32>,
        previous_risks: &[RiskPill],
    ) -> Self {
        self.location = match folder_label {
            None => catalog.tr("workbench-status-unsaved"),
            Some(path) => {
                let state = if unsaved {
                    "workbench-status-changed"
                } else {
                    "workbench-status-saved"
                };
                format!("{path} · {}", catalog.tr(state))
            }
        };
        for pill in &mut self.risk_pills {
            let same = |p: &&RiskPill| p.label == pill.label && p.tone == pill.tone;
            if let Some(before) = previous_risks.iter().find(same) {
                let count = |n| isize::try_from(n).unwrap_or(isize::MAX);
                pill.delta = count(pill.count).saturating_sub(count(before.count));
            }
        }
        Self {
            unsaved,
            read_only,
            picked_hint,
            table,
            tree_zoom,
            ..self
        }
    }
}

/// "Attacker filter: -n", or that it is on when it excludes nothing.
fn attacker_text(snap: &StatusSnapshot, words: &Catalog) -> String {
    if snap.attacker_excluded > 0 {
        let n = snap.attacker_excluded.to_string();
        words.tr_with("status-attacker-excluded", &[("n", &n)])
    } else {
        words.tr("status-attacker-active")
    }
}

/// "2 errors · 3 warnings".
pub(super) fn diagnostics_text(errors: usize, warnings: usize, words: &Catalog) -> String {
    let (errors, warnings) = (errors.to_string(), warnings.to_string());
    let args = [("errors", &*errors), ("warnings", &*warnings)];
    words.tr_with("status-diagnostics", &args)
}

/// Renders the v3 single-row top bar: brand, project chip, methodology badge,
/// persistent read-only pill (when locked), clickable `Go to anything` search
/// pill, and toolbar action buttons.
pub(super) fn render_top_bar(
    name: &str,
    snap: &StatusSnapshot,
    tools: Vec<Button>,
    words: &Catalog,
    tokens: &Tokens,
    dark_mode: bool,
    cx: &mut Context<Workbench>,
) -> Stateful<Div> {
    let title_bar_bg = cx.theme().title_bar;
    let ink = color(&tokens.ink);
    let muted = color(&tokens.ink_muted);
    let line = color(&tokens.line);
    let line_strong = color(&tokens.line_strong);
    let surface = color(&tokens.surface);
    let mac = cfg!(target_os = "macos");
    let palette_keys = super::commands::launch_keymap(cx)
        .keys_for("palette")
        .map(|k| shortcut_label(k, mac))
        .unwrap_or_default();

    let project_label = if snap.unsaved {
        format!("{name} •")
    } else {
        name.to_owned()
    };

    let search_pill = h_flex()
        .id("top-bar-palette")
        .items_center()
        .justify_between()
        .gap_4()
        .min_w(px(200.))
        .px_2p5()
        .py_0p5()
        .rounded_md()
        .bg(surface)
        .border_1()
        .border_color(line_strong)
        .text_xs()
        .text_color(muted)
        .cursor_pointer()
        .pressable()
        .on_click(cx.listener(|w, _, window, cx| w.run("palette", window, cx)))
        .child(said(words.tr("cmd-palette")))
        .when(!palette_keys.is_empty(), |d| {
            d.child(div().text_color(muted).child(said(palette_keys)))
        });

    h_flex()
        .id("workbench-top-bar")
        .h(px(40.))
        .px_3()
        .gap_2()
        .bg(title_bar_bg)
        .border_b_1()
        .border_color(line)
        .items_center()
        .child(
            div()
                .text_sm()
                .font_semibold()
                .text_color(ink)
                .child("AegisTARA"),
        )
        .child(bar_sep(line))
        .child(
            div()
                .id("top-bar-project")
                .px_2()
                .py_0p5()
                .rounded_md()
                .bg(surface)
                .border_1()
                .border_color(line)
                .text_xs()
                .font_semibold()
                .text_color(ink)
                .child(said(project_label)),
        )
        .child(
            div()
                .px_1p5()
                .py_0p5()
                .rounded_sm()
                .text_xs()
                .text_color(muted)
                .child(said(snap.methodology.clone())),
        )
        .when_some(snap.read_only.as_deref(), |d, reason| {
            let tip = SharedString::from(reason.to_owned());
            d.child(
                div()
                    .id("top-bar-read-only")
                    .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
                    .child(hazard_pill(words.tr("read-only"), true, dark_mode)),
            )
        })
        .when(snap.attacker_filtered, |d| {
            let text = attacker_text(snap, words);
            let tip = SharedString::from(words.tr("status-open-attacker"));
            d.child(
                div()
                    .id("top-bar-attacker-filter")
                    .cursor_pointer()
                    .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
                    .pressable()
                    .on_click(cx.listener(|w, _, window, cx| w.open(ATTACKER_PROFILE, window, cx)))
                    .child(hazard_pill(text, false, dark_mode)),
            )
        })
        .child(search_pill)
        .child(div().flex_1())
        .children(tools)
}

/// Renders the dismissible transient notice bar above the status bar whenever
/// `note` is present, keeping persistent status telemetry untouched.
pub(super) fn render_notice_bar(
    note: &str,
    tokens: &Tokens,
    dark_mode: bool,
    cx: &mut Context<Workbench>,
) -> Stateful<Div> {
    let (bg, fg) = if dark_mode {
        (color("#3D2B08"), color("#F5C451"))
    } else {
        (color("#FEF3D6"), color("#7A4D00"))
    };
    h_flex()
        .id("workbench-notice-bar")
        .w_full()
        .px_3()
        .py_1()
        .gap_2()
        .items_center()
        .bg(bg)
        .border_t_1()
        .border_color(color(&tokens.line))
        .text_xs()
        .text_color(fg)
        .child(Icon::new(IconName::TriangleAlert).xsmall())
        .child(div().flex_1().truncate().child(said(note.to_owned())))
        .child(
            Button::new("dismiss-notice")
                .ghost()
                .xsmall()
                .icon(IconName::Close)
                .on_click(cx.listener(|w, _, _, cx| w.set_note(None, cx))),
        )
}

/// Renders the slotted live operational status bar at the bottom of the window.
pub(super) fn render_status_bar(
    snap: &StatusSnapshot,
    words: &Catalog,
    tokens: &Tokens,
    dark_mode: bool,
    cx: &mut Context<Workbench>,
) -> Stateful<Div> {
    let status_bg = cx.theme().status_bar;
    let muted = color(&tokens.ink_muted);
    let line = color(&tokens.line);
    let err_col = color(&tokens.error);
    let warn_col = color(&tokens.warning);

    let risk_pills: Vec<_> = snap
        .risk_pills
        .iter()
        .enumerate()
        .map(|(ix, pill)| {
            let (bg, fg) = tone_pill_colors(pill.tone, dark_mode, tokens);
            let text = if pill.delta > 0 {
                format!("{} {} (+{})", pill.label, pill.count, pill.delta)
            } else if pill.delta < 0 {
                format!("{} {} ({})", pill.label, pill.count, pill.delta)
            } else {
                format!("{} {}", pill.label, pill.count)
            };
            let tip = SharedString::from(words.tr_with(
                "status-filter-risks",
                &[("level", &pill.label), ("n", &pill.count.to_string())],
            ));
            let level = pill.label.clone();
            div()
                .id(("status-risk-pill", ix))
                .rounded_sm()
                .cursor_pointer()
                .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
                .pressable()
                .on_click(cx.listener(move |w, _, window, cx| {
                    w.open_risks_filtered(&level, window, cx);
                }))
                .child(pill_box(bg, fg).child(said(text)))
        })
        .collect();

    let diag_text = diagnostics_text(snap.errors, snap.warnings, words);
    let diag_tip = SharedString::from(words.tr("status-open-problems"));
    let diag_color = if snap.errors > 0 {
        err_col
    } else if snap.warnings > 0 {
        warn_col
    } else {
        muted
    };

    let diagnostics = h_flex()
        .id("status-diagnostics")
        .items_center()
        .gap_1()
        .px_1p5()
        .py_0p5()
        .rounded_sm()
        .cursor_pointer()
        .text_color(diag_color)
        .tooltip(move |window, cx| Tooltip::new(diag_tip.clone()).build(window, cx))
        .pressable()
        .on_click(cx.listener(|w, _, window, cx| w.open_bottom_problems(window, cx)))
        .child(
            Icon::new(if snap.errors > 0 {
                IconName::CircleX
            } else if snap.warnings > 0 {
                IconName::TriangleAlert
            } else {
                IconName::Check
            })
            .xsmall(),
        )
        .child(said(diag_text));

    let table_info = snap.table.map(|t| {
        let rows = if t.filtered {
            let (shown, total) = (t.shown_rows.to_string(), t.total_rows.to_string());
            words.tr_with(
                "status-rows-filtered",
                &[("shown", &shown), ("total", &total)],
            )
        } else {
            words.tr_with("status-rows", &[("n", &t.total_rows.to_string())])
        };
        let label = if t.selected_rows > 0 {
            let n = t.selected_rows.to_string();
            format!(
                "{} · {rows}",
                words.tr_with("status-selected", &[("n", &n)])
            )
        } else {
            rows
        };
        div()
            .id("status-table-telemetry")
            .text_color(muted)
            .child(said(label))
    });

    let theme_label = words.tr(if dark_mode {
        "status-dark"
    } else {
        "status-light"
    });

    h_flex()
        .id("workbench-status-bar")
        .h(px(28.))
        .px_3()
        .gap_2()
        .items_center()
        .bg(status_bg)
        .border_t_1()
        .border_color(line)
        .text_xs()
        .text_color(muted)
        // Left: location, read-only hazard, attacker filter hazard, pick-up hint
        .child(div().truncate().child(said(snap.location.clone())))
        .when_some(snap.read_only.as_ref(), |d, reason| {
            let tip = SharedString::from(reason.clone());
            d.child(bar_sep(line)).child(
                div()
                    .id("status-read-only")
                    .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
                    .child(hazard_pill(words.tr("read-only"), true, dark_mode)),
            )
        })
        .when(snap.attacker_filtered, |d| {
            let text = attacker_text(snap, words);
            let tip = SharedString::from(words.tr("status-open-attacker"));
            d.child(bar_sep(line)).child(
                div()
                    .id("status-attacker-filter")
                    .cursor_pointer()
                    .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
                    .pressable()
                    .on_click(cx.listener(|w, _, window, cx| w.open(ATTACKER_PROFILE, window, cx)))
                    .child(hazard_pill(text, false, dark_mode)),
            )
        })
        .when_some(snap.picked_hint.as_ref(), |d, hint| {
            d.child(bar_sep(line)).child(
                div()
                    .text_color(color(&tokens.accent))
                    .child(said(hint.clone())),
            )
        })
        // Center: live risk pills + clickable diagnostics
        .when(!snap.risk_pills.is_empty(), |d| {
            d.child(bar_sep(line))
                .child(h_flex().items_center().gap_1().children(risk_pills))
        })
        .child(bar_sep(line))
        .child(diagnostics)
        // Spacer
        .child(div().flex_1())
        // Right: active table selection/filter count, tree zoom, dock toggle, theme toggle
        .children(table_info)
        .when(snap.table.is_some(), |d| d.child(bar_sep(line)))
        .when_some(snap.tree_zoom, |d, pct| {
            let tip = SharedString::from(words.tr("status-zoom-reset"));
            d.child(
                div()
                    .id("status-tree-zoom")
                    .cursor_pointer()
                    .text_color(muted)
                    .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
                    .pressable()
                    .on_click(cx.listener(|w, _, _, cx| w.reset_active_tree_zoom(cx)))
                    .child(said(
                        words.tr_with("status-zoom", &[("n", &pct.to_string())]),
                    )),
            )
            .child(bar_sep(line))
        })
        .child(
            div()
                .id("status-toggle-dock")
                .cursor_pointer()
                .px_1()
                .rounded_sm()
                .pressable()
                .on_click(cx.listener(|w, _, window, cx| w.run("toggle-bottom-dock", window, cx)))
                .child(said(words.tr("status-dock"))),
        )
        .child(bar_sep(line))
        .child(
            div()
                .id("status-toggle-theme")
                .cursor_pointer()
                .px_1()
                .rounded_sm()
                .pressable()
                .on_click(cx.listener(|w, _, window, cx| w.run("toggle-theme", window, cx)))
                .child(said(theme_label)),
        )
}
