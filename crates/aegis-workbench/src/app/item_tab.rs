//! System item definition tab (`SystemItem.dc.html`): the components,
//! trust boundaries and data flows drawn as one schematic. The layout is the
//! display list `aegis_client::item_diagram` returns; this view paints it. A
//! component box lists the threats against it, and each opens.

use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;

use aegis_canvas::{Align, Item, Paint, Point, Rect};
use aegis_client::base::{BaseMark, ReviewKind};
use aegis_client::commands::Edit;
use aegis_client::diagram;
use aegis_client::explorer::Owner;
use aegis_client::i18n::Catalog;
use aegis_client::item_diagram::{ComponentBox, ItemDiagram};
use aegis_client::templates::IntegrationRow;
use aegis_client::view::Selection;
use aegis_model::{ComponentId, ComponentPosition, ElementId, ElementRef};
use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, AnyWindowHandle, AppContext as _, Bounds, Context, Div, Entity, FocusHandle,
    Focusable as _, Hsla, InteractiveElement as _, IntoElement, KeyDownEvent, MouseButton,
    MouseDownEvent, MouseMoveEvent, ParentElement as _, PathBuilder, Pixels, Render, SharedString,
    StatefulInteractiveElement as _, Styled as _, WeakEntity, Window, canvas, div, point, px,
};
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::input::{Input, Textarea, TextareaState};
use gpui_component::{
    ActiveTheme as _, Disableable as _, Sizable as _, StyledExt as _, h_flex, v_flex,
};

use super::color;
use super::item_text_page::{EntryRename, EntrySlot, TextSlot};
use super::panels::dock_panel;
use super::widgets::{
    HoldsKeyboard as _, Pressable as _, ZOOM_ANIM_MS, breadcrumb_bar, ease_out_quint, fade_in,
    said, styled_chip,
};
use super::workbench::Workbench;
use crate::theme::{Tokens, dark, light};

/// The integration properties of a system made from a template, with
/// Yes/No answers (job 211).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IntegrationStrip {
    /// The system.
    pub system: ElementId,
    /// Strip heading.
    pub title: SharedString,
    /// Which template and version the system was made from.
    pub source: SharedString,
    /// Text of the Yes chip.
    pub yes: SharedString,
    /// Text of the No chip.
    pub no: SharedString,
    /// One row per answer.
    pub rows: Vec<IntegrationRow>,
}

/// One row of the Base changed strip (job 212).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReviewLine {
    /// What the row says.
    pub text: SharedString,
    /// What applying does with the row.
    pub kind: ReviewKind,
    /// The (take, keep) chip texts, on rows the user decides.
    pub pick: Option<(SharedString, SharedString)>,
}

/// The Base changed review of a system against a newer template version.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReviewStrip {
    /// The system.
    pub system: ElementId,
    /// Strip heading.
    pub title: SharedString,
    /// One line per review row.
    pub rows: Vec<ReviewLine>,
    /// Per row: the take chip is chosen.
    pub choices: Vec<bool>,
    /// Text of the Apply button.
    pub apply: SharedString,
}

/// The page on show in the Item definition tab.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ItemPage {
    /// The drawing.
    #[default]
    Schematic,
    /// The Description and Scope texts.
    Text,
    /// The Mermaid sketch of the item specification.
    Sketch,
}

const DRAG_THRESHOLD_PX: f32 = 4.0;
/// The smallest zoom chosen without the user.
const READABLE_ZOOM: f32 = 0.6;
const ITEM_ZOOM_MIN: f32 = 0.4;
const ITEM_ZOOM_MAX: f32 = 2.5;

struct BoxDrag {
    component: ComponentId,
    original_rect: Rect,
    press: gpui::Point<Pixels>,
    preview: Option<ComponentPosition>,
}

fn clamp_coord(value: f32) -> u16 {
    value.clamp(0.0, f32::from(u16::MAX)).round() as u16
}

/// The item definition schematic.
pub struct ItemTab {
    focus_handle: FocusHandle,
    title: SharedString,
    project_name: SharedString,
    diagram: Option<ItemDiagram>,
    pub(super) base_marks: HashMap<ComponentId, BaseMark>,
    pub(super) picked: Option<ComponentId>,
    integration: Option<IntegrationStrip>,
    review: Option<ReviewStrip>,
    pub(super) workbench: WeakEntity<Workbench>,
    pub(super) owner: Owner,
    pub(super) catalog: Rc<Catalog>,
    pub(super) window: AnyWindowHandle,
    page: ItemPage,
    pub(super) texts: Vec<TextSlot>,
    pub(super) source: bool,
    pub(super) functions: Vec<EntrySlot>,
    pub(super) assumptions: Vec<EntrySlot>,
    pub(super) entry_seq: usize,
    pub(super) renaming: Option<EntryRename>,
    pub(super) read_only: bool,
    pub(super) connecting: Option<ComponentId>,
    drag: Option<BoxDrag>,
    suppress_click: bool,
    zoom: f32,
    /// Eased zoom in flight: the painted zoom lerps from the stored value
    /// toward `zoom`. `None` paints `zoom` directly.
    zoom_anim: Option<(f32, Instant)>,
    /// Whether the zoom follows the size of the drawing area: until the user
    /// zooms.
    auto_zoom: bool,
    pub(super) refocus: bool,
    /// The Mermaid source editor of the sketch page, created on first show.
    sketch_input: Option<Entity<TextareaState>>,
    /// Whether the editor was filled from the stored sketch once.
    sketch_loaded: bool,
    light: Tokens,
    dark: Tokens,
}

dock_panel!(ItemTab, "ItemTab");

impl ItemTab {
    /// Builds the tab of `owner` around `diagram`.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        title: SharedString,
        project_name: SharedString,
        diagram: Option<ItemDiagram>,
        owner: Owner,
        catalog: Rc<Catalog>,
        window: AnyWindowHandle,
        workbench: WeakEntity<Workbench>,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            focus_handle: cx.focus_handle(),
            title,
            project_name,
            diagram,
            base_marks: HashMap::new(),
            picked: None,
            integration: None,
            review: None,
            workbench,
            owner,
            catalog,
            window,
            page: ItemPage::Schematic,
            texts: Vec::new(),
            source: false,
            functions: Vec::new(),
            assumptions: Vec::new(),
            entry_seq: 0,
            renaming: None,
            read_only: false,
            connecting: None,
            drag: None,
            suppress_click: false,
            zoom: 1.0,
            zoom_anim: None,
            auto_zoom: true,
            refocus: false,
            sketch_input: None,
            sketch_loaded: false,
            light: light(),
            dark: dark(),
        }
    }

    /// The page on show.
    #[must_use]
    pub fn page(&self) -> ItemPage {
        self.page
    }

    /// Current schematic zoom percentage (e.g. `100` for 1:1).
    #[must_use]
    pub fn zoom_percent(&self) -> u32 {
        (self.zoom * 100.0).round().max(1.0) as u32
    }

    /// Zooms the schematic in by 20%, eased.
    pub fn zoom_in(&mut self, cx: &mut Context<Self>) {
        self.auto_zoom = false;
        self.set_zoom_animated((self.zoom * 1.2).clamp(ITEM_ZOOM_MIN, ITEM_ZOOM_MAX), cx);
    }

    /// Zooms the schematic out by 20%, eased.
    pub fn zoom_out(&mut self, cx: &mut Context<Self>) {
        self.auto_zoom = false;
        self.set_zoom_animated((self.zoom / 1.2).clamp(ITEM_ZOOM_MIN, ITEM_ZOOM_MAX), cx);
    }

    /// Resets schematic zoom to 100%, eased.
    pub fn zoom_reset(&mut self, cx: &mut Context<Self>) {
        self.auto_zoom = false;
        self.set_zoom_animated(1.0, cx);
    }

    /// Zooms the schematic directly from a touchpad pinch gesture; the
    /// gesture itself supplies the smoothing.
    pub fn zoom_by_pinch(&mut self, delta: f32, cx: &mut Context<Self>) {
        let factor = (1.0 + delta).clamp(0.5, 2.0);
        self.auto_zoom = false;
        self.zoom_anim = None;
        self.zoom = (self.zoom * factor).clamp(ITEM_ZOOM_MIN, ITEM_ZOOM_MAX);
        cx.notify();
    }

    /// Sets the logical zoom immediately and eases the painted zoom toward
    /// it over [`ZOOM_ANIM_MS`]; skipped under reduce-motion.
    fn set_zoom_animated(&mut self, zoom: f32, cx: &mut Context<Self>) {
        let from = self.painted_zoom();
        self.zoom = zoom;
        if cx.reduce_motion() || (from - zoom).abs() < f32::EPSILON {
            self.zoom_anim = None;
        } else {
            self.zoom_anim = Some((from, Instant::now()));
        }
        cx.notify();
    }

    /// The zoom as painted: the logical one, or the eased one while a zoom
    /// animation is in flight.
    fn painted_zoom(&self) -> f32 {
        if let Some((from, start)) = &self.zoom_anim {
            let t = start.elapsed().as_millis() as f32 / ZOOM_ANIM_MS as f32;
            from + (self.zoom - from) * ease_out_quint(t)
        } else {
            self.zoom
        }
    }

    /// Advances the zoom animation one frame; called from `on_next_frame`.
    fn tick_zoom_anim(&mut self, cx: &mut Context<Self>) {
        if self
            .zoom_anim
            .as_ref()
            .is_some_and(|(_, start)| start.elapsed().as_millis() >= ZOOM_ANIM_MS)
        {
            self.zoom_anim = None;
        }
        cx.notify();
    }

    /// Takes the size of the drawing area and shrinks the schematic to it,
    /// as far as it stays readable.
    fn measured(&mut self, width: f32, height: f32, cx: &mut Context<Self>) {
        let Some(d) = self.diagram.as_ref().filter(|_| self.auto_zoom) else {
            return;
        };
        let fit = (width / d.size.w.max(1.0)).min(height / d.size.h.max(1.0));
        let zoom = fit.clamp(READABLE_ZOOM, 1.0);
        if (zoom - self.zoom).abs() > 0.005 {
            self.zoom_anim = None;
            self.zoom = zoom;
            cx.notify();
        }
    }

    /// Shows `page`; leaving the Text page stores every open text.
    pub fn set_page(&mut self, page: ItemPage, cx: &mut Context<Self>) {
        if self.page == ItemPage::Text && page != ItemPage::Text {
            for editor in self.all_editors() {
                editor.update(cx, |e, cx| {
                    if e.is_editing() {
                        e.commit(cx);
                    }
                });
            }
        }
        self.drag = None;
        self.page = page;
        cx.notify();
    }

    /// The drawing on show; `None` for a project without components.
    #[must_use]
    pub fn diagram(&self) -> Option<&ItemDiagram> {
        self.diagram.as_ref()
    }

    /// The picked component box, while it is still drawn.
    #[must_use]
    pub fn picked(&self) -> Option<&ComponentBox> {
        let id = self.picked?;
        self.diagram.as_ref()?.boxes.iter().find(|b| b.id == id)
    }

    /// Picks box `n` of the drawing, listing its threats.
    pub fn pick_box(&mut self, n: usize, cx: &mut Context<Self>) {
        if let Some(b) = self.diagram.as_ref().and_then(|d| d.boxes.get(n)) {
            self.picked = Some(b.id);
            cx.notify();
        }
    }

    /// Opens threat `row` of the picked component in its table.
    pub fn open_threat(&mut self, row: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(&(threat, _)) = self.picked().and_then(|b| b.threats.get(row)) else {
            return;
        };
        let wb = self.workbench.clone();
        // The workbench may refresh this tab while it opens the threat.
        window.defer(cx, move |window, cx| {
            let _ = wb.update(cx, |w, cx| {
                w.open_target(Selection::Threat(threat), window, cx);
            });
        });
    }

    /// Up and down walk the components, Enter opens the first threat (or
    /// ends a data flow), F2 renames, Delete removes, Escape stops connecting
    /// or closes the list. Keys typed into the rename input are left alone.
    fn on_key(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.page != ItemPage::Schematic {
            return;
        }
        if let Some((_, input, _)) = &self.renaming
            && input.read(cx).focus_handle(cx).is_focused(window)
        {
            return;
        }
        let key = ev.keystroke.key.as_str();
        // On a button in the page, these are for that button.
        if matches!(key, "enter" | "space" | "delete" | "backspace")
            && !self.focus_handle.is_focused(window)
        {
            return;
        }
        let boxes = self.diagram.as_ref().map_or(0, |d| d.boxes.len());
        let at = self.picked().map(|b| b.id).and_then(|id| {
            let d = self.diagram.as_ref()?;
            d.boxes.iter().position(|b| b.id == id)
        });
        match key {
            "down" if boxes > 0 => {
                self.pick_box(at.map_or(0, |a| (a + 1).min(boxes - 1)), cx);
            }
            "up" if boxes > 0 => self.pick_box(at.map_or(0, |a| a.saturating_sub(1)), cx),
            "enter" if self.connecting.is_some() => {
                if let Some(a) = at {
                    self.connect_to(a, cx);
                }
            }
            "enter" if at.is_some() => self.open_threat(0, window, cx),
            "f2" => {
                if let Some(id) = self.picked().map(|b| b.id) {
                    self.begin_rename(ElementRef::Component(id), window, cx);
                }
            }
            "delete" | "backspace" if at.is_some() => {
                self.remove_picked(cx);
            }
            "escape" if self.drag.is_some() => {
                self.drag = None;
                cx.notify();
            }
            "escape" if self.connecting.is_some() => self.cancel_connect(cx),
            "escape" if at.is_some() => {
                self.picked = None;
                cx.notify();
            }
            "+" | "=" => self.zoom_in(cx),
            "-" => self.zoom_out(cx),
            "0" => self.zoom_reset(cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    /// Shows `diagram`, built by the workbench after an edit.
    pub fn set_diagram(
        &mut self,
        project_name: SharedString,
        diagram: Option<ItemDiagram>,
        cx: &mut Context<Self>,
    ) {
        self.project_name = project_name;
        self.diagram = diagram;
        self.drag = None;
        cx.notify();
    }

    /// Shows the integration properties strip, or hides it with `None`.
    pub fn set_integration(&mut self, strip: Option<IntegrationStrip>, cx: &mut Context<Self>) {
        self.integration = strip;
        cx.notify();
    }

    /// Inheritance status displayed on the component box with this ID.
    #[must_use]
    pub fn base_mark(&self, component: ComponentId) -> Option<BaseMark> {
        self.base_marks.get(&component).copied()
    }

    /// The integration properties on show, for a system made from a template.
    #[must_use]
    pub fn integration(&self) -> Option<&IntegrationStrip> {
        self.integration.as_ref()
    }

    /// Switches the answer of integration row `row`; undo switches it back.
    pub fn toggle_integration(&mut self, row: usize, cx: &mut Context<Self>) {
        let Some(strip) = &self.integration else {
            return;
        };
        let Some(r) = strip.rows.get(row) else {
            return;
        };
        let system = strip.system;
        let edit = Edit::SetConditionPresent {
            condition: r.condition,
            present: !r.present,
        };
        let Some(wb) = self.workbench.upgrade() else {
            return;
        };
        let me = cx.entity_id();
        let strip = wb.update(cx, |w, cx| {
            w.apply_edit_skipping(&edit, Some(me), cx);
            w.integration_strip(system)
        });
        self.integration = strip;
        cx.notify();
    }

    /// Shows the Base changed strip, or hides it with `None`.
    pub fn set_review(&mut self, strip: Option<ReviewStrip>, cx: &mut Context<Self>) {
        self.review = strip;
        cx.notify();
    }

    /// The Base changed review on show.
    #[must_use]
    pub fn review(&self) -> Option<&ReviewStrip> {
        self.review.as_ref()
    }

    /// Chooses the take (`true`) or keep chip of review row `row`.
    pub fn choose(&mut self, row: usize, take: bool, cx: &mut Context<Self>) {
        let Some(s) = &mut self.review else {
            return;
        };
        if s.rows.get(row).is_some_and(|r| r.pick.is_some())
            && let Some(c) = s.choices.get_mut(row)
        {
            *c = take;
            cx.notify();
        }
    }

    /// Applies the Base changed review with the chosen chips in one undo
    /// step; `false` when the workbench refused it.
    pub fn apply_review(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(s) = &self.review else {
            return false;
        };
        let Some(wb) = self.workbench.upgrade() else {
            return false;
        };
        let (system, take_base) = (s.system, s.choices.clone());
        let me = cx.entity_id();
        let (ok, view) = wb.update(cx, |w, cx| {
            let edit = Edit::ApplyBaseReview {
                pack: Arc::clone(w.library()),
                system,
                take_base,
                language: w.catalog.language(),
            };
            let ok = w.apply_edit_skipping(&edit, Some(me), cx);
            (ok, w.item_view(self.owner))
        });
        self.base_marks = view.base_marks;
        self.set_diagram(view.project_name, view.diagram, cx);
        self.review = view.review;
        self.integration = view.strip;
        ok
    }
}

impl ItemTab {
    /// The Base changed strip: heading, one line per row with Take and Keep
    /// (or Add and Skip) chips where the user decides, then Apply.
    fn review_view(&self, s: &ReviewStrip, t: &Tokens, cx: &mut Context<Self>) -> impl IntoElement {
        let (ink, muted, line) = (color(&t.ink), color(&t.ink_muted), color(&t.line));
        let (wash, accent, surface) = (color(&t.accent_wash), color(&t.accent), color(&t.surface));
        let header = h_flex()
            .px_3()
            .py_1p5()
            .bg(color(&t.raised))
            .border_b_1()
            .border_color(line)
            .text_xs()
            .text_color(muted)
            .child(said(s.title.clone()));
        let rows = s.rows.iter().enumerate().map(|(i, r)| {
            let taken = s.choices.get(i).copied().unwrap_or(false);
            let chip = |id: &'static str, label: SharedString, take: bool| {
                let on = taken == take;
                let base = if on {
                    styled_chip(wash, accent)
                } else {
                    styled_chip(surface, line)
                };
                base.id(SharedString::from(format!("review-pick-{i}-{id}")))
                    .cursor_pointer()
                    .text_color(if on { ink } else { muted })
                    .child(said(label))
                    .pressable()
                    .aria_toggled(on.into())
                    .on_click(cx.listener(move |this, _, _, cx| this.choose(i, take, cx)))
            };
            h_flex()
                .gap_2()
                .px_3()
                .py_1()
                .text_sm()
                .child(div().flex_1().child(said(r.text.clone())))
                .when_some(r.pick.clone(), |row, (take, keep)| {
                    row.child(chip("take", take, true))
                        .child(chip("keep", keep, false))
                })
        });
        let apply = h_flex().px_3().py_1().child(
            styled_chip(wash, accent)
                .id("review-apply")
                .cursor_pointer()
                .text_color(ink)
                .child(said(s.apply.clone()))
                .pressable()
                .on_click(cx.listener(|this, _, _, cx| {
                    this.apply_review(cx);
                })),
        );
        div()
            .flex()
            .flex_col()
            .border_b_1()
            .border_color(line)
            .child(header)
            .children(rows)
            .child(apply)
    }

    /// The integration properties strip: heading, source, then one row per
    /// answer with Yes and No chips, the current answer highlighted.
    fn integration_view(
        &self,
        s: &IntegrationStrip,
        t: &Tokens,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let (ink, muted, line) = (color(&t.ink), color(&t.ink_muted), color(&t.line));
        let (wash, accent, surface) = (color(&t.accent_wash), color(&t.accent), color(&t.surface));
        let header = h_flex()
            .gap_3()
            .px_3()
            .py_1p5()
            .bg(color(&t.raised))
            .border_b_1()
            .border_color(line)
            .text_xs()
            .text_color(muted)
            .child(said(s.title.clone()))
            .child(said(s.source.clone()));
        let rows = s.rows.iter().enumerate().map(|(i, r)| {
            let chip = |id: &'static str, label: SharedString, on: bool| {
                let base = if on {
                    styled_chip(wash, accent)
                } else {
                    styled_chip(surface, line)
                };
                base.id((id, i))
                    .cursor_pointer()
                    .text_color(if on { ink } else { muted })
                    .child(said(label))
                    .when(!on, |c| {
                        c.pressable().on_click(cx.listener(move |this, _, _, cx| {
                            this.toggle_integration(i, cx);
                        }))
                    })
            };
            h_flex()
                .gap_2()
                .px_3()
                .py_1()
                .text_sm()
                .child(div().flex_1().child(said(r.label.clone())))
                .child(chip("integration-yes", s.yes.clone(), r.present))
                .child(chip("integration-no", s.no.clone(), !r.present))
        });
        div()
            .flex()
            .flex_col()
            .border_b_1()
            .border_color(line)
            .child(header)
            .children(rows)
    }
}

fn paint_color(paint: Paint, t: &Tokens) -> Hsla {
    match paint {
        Paint::Sheet => color(&t.sidebar),
        Paint::Panel => color(&t.surface),
        Paint::Ink => color(&t.ink),
        Paint::Graphite | Paint::Tone(_) => color(&t.ink_muted),
        Paint::Rule => color(&t.line_strong),
        Paint::Wash => color(&t.raised),
        Paint::Accent => color(&t.accent),
        Paint::AccentWash => color(&t.accent_wash),
    }
}

impl ItemTab {
    /// The Schematic and Text page buttons.
    fn page_row(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let button = |id: &'static str, page: ItemPage| {
            let b = Button::new(id).small().label(self.catalog.tr(id));
            let b = if self.page == page {
                b.primary()
            } else {
                b.ghost()
            };
            b.on_click(cx.listener(move |this, _, _, cx| this.set_page(page, cx)))
        };
        h_flex()
            .gap_1()
            .px_3()
            .py_1()
            .child(button("item-page-schematic", ItemPage::Schematic))
            .child(button("item-page-text", ItemPage::Text))
            .child(button("item-page-sketch", ItemPage::Sketch))
    }

    /// The Mermaid sketch page: the source editor on the left, the live
    /// preview on the right. The source is stored on the item's backing
    /// document row (`document-id` = `item-diagram`).
    fn sketch_page(
        &mut self,
        t: &Tokens,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let (ink, muted, line) = (color(&t.ink), color(&t.ink_muted), color(&t.line));
        if self.sketch_input.is_none() {
            self.sketch_input = Some(cx.new(|cx| TextareaState::new(window, cx).auto_grow(10, 40)));
        }
        if !self.sketch_loaded {
            self.sketch_loaded = true;
            let src = self
                .workbench
                .upgrade()
                .map(|wb| {
                    let project = wb.read(cx).workspace().project();
                    diagram::item_diagram_source(project).to_owned()
                })
                .unwrap_or_default();
            if let Some(input) = &self.sketch_input {
                input.update(cx, |s, cx| s.set_value(src, window, cx));
            }
        }
        let value = self
            .sketch_input
            .as_ref()
            .map(|i| i.read(cx).value().to_string())
            .unwrap_or_default();
        let parsed = diagram::parse_mermaid(&value);

        let input = self.sketch_input.clone().expect("created above");
        let apply = Button::new("sketch-apply")
            .small()
            .label(self.catalog.tr("grid-apply"))
            .disabled(self.read_only)
            .on_click(cx.listener(|this, _, window, cx| this.apply_sketch(window, cx)));
        let editor = v_flex()
            .w(px(360.))
            .flex_shrink_0()
            .border_r_1()
            .border_color(line)
            .p_3()
            .gap_2()
            .child(
                h_flex()
                    .justify_between()
                    .items_center()
                    .child(
                        div()
                            .text_sm()
                            .font_semibold()
                            .text_color(ink)
                            .child(said(self.catalog.tr("sketch-title"))),
                    )
                    .child(apply),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(muted)
                    .child(said(self.catalog.tr("sketch-hint"))),
            )
            .child(
                div()
                    .id("sketch-editor")
                    .w_full()
                    .max_h(px(320.))
                    .overflow_scroll()
                    .border_1()
                    .border_color(line)
                    .rounded_md()
                    .bg(color(&t.surface))
                    .font_family(super::widgets::mono_font())
                    .child(Textarea::new(&input).appearance(false).bordered(false)),
            );

        let preview: AnyElement = match &parsed {
            Ok(d) => {
                let (list, size) = diagram::to_display_list(d);
                let view = self.sketch_preview(&list, size, t, cx);
                div()
                    .id("sketch-preview")
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .overflow_scroll()
                    .p_3()
                    .child(view)
                    .into_any_element()
            }
            Err(err) => div()
                .flex_1()
                .p_3()
                .text_sm()
                .text_color(color(&t.error))
                .child(said(err.text_in(&self.catalog)))
                .into_any_element(),
        };

        h_flex()
            .size_full()
            .child(editor)
            .child(preview)
            .into_any_element()
    }

    /// Stores the sketch source through the workbench, one edit per step so
    /// the backing document row can be created first.
    fn apply_sketch(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(input) = &self.sketch_input else {
            return;
        };
        let value = input.read(cx).value().to_string();
        let Some(wb) = self.workbench.upgrade() else {
            return;
        };
        let me = cx.entity_id();
        let edits = wb.read_with(cx, |w, _| {
            diagram::set_item_diagram_edits(w.workspace().project(), &value, &w.catalog)
        });
        for edit in edits {
            wb.update(cx, |w, cx| {
                w.apply_edit_skipping(&edit, Some(me), cx);
            });
        }
        let _ = window;
    }

    /// Paints a sketch display list: lines on a canvas layer, boxes and text
    /// as absolutely positioned divs (same pattern as the schematic).
    fn sketch_preview(
        &self,
        list: &aegis_canvas::DisplayList,
        size: aegis_canvas::Size,
        t: &Tokens,
        _cx: &mut Context<Self>,
    ) -> Div {
        let lines: Vec<(Vec<Point>, Hsla, f32)> = list
            .items
            .iter()
            .filter_map(|item| match item {
                Item::Polyline { points, stroke } => {
                    Some((points.clone(), paint_color(stroke.paint, t), stroke.width))
                }
                Item::Curve {
                    from,
                    c1,
                    c2,
                    to,
                    stroke,
                } => Some((
                    vec![*from, *c1, *c2, *to],
                    paint_color(stroke.paint, t),
                    -stroke.width,
                )),
                _ => None,
            })
            .collect();
        let layer = canvas(
            move |_, _, _| {},
            move |bounds: Bounds<Pixels>, (), window, _| {
                let at = |p: &Point| point(bounds.origin.x + px(p.x), bounds.origin.y + px(p.y));
                for (pts, col, w) in &lines {
                    let mut pb = PathBuilder::stroke(px(w.abs().max(0.75)));
                    if *w < 0.0 && pts.len() == 4 {
                        pb.move_to(at(&pts[0]));
                        pb.cubic_bezier_to(at(&pts[3]), at(&pts[1]), at(&pts[2]));
                    } else if let Some((first, rest)) = pts.split_first() {
                        pb.move_to(at(first));
                        for p in rest {
                            pb.line_to(at(p));
                        }
                    }
                    if let Ok(path) = pb.build() {
                        window.paint_path(path, *col);
                    }
                }
            },
        )
        .size_full()
        .absolute()
        .top_0()
        .left_0();
        let mut surface = div().relative().w(px(size.w)).h(px(size.h)).child(layer);
        for (n, item) in list.items.iter().enumerate() {
            match item {
                Item::Rect {
                    rect,
                    fill,
                    stroke,
                    radius,
                    ..
                } => {
                    let mut el = div()
                        .id(("sketch-rect", n))
                        .absolute()
                        .left(px(rect.origin.x))
                        .top(px(rect.origin.y))
                        .w(px(rect.size.w))
                        .h(px(rect.size.h))
                        .rounded(px(*radius));
                    if let Some(fill) = fill {
                        el = el.bg(paint_color(*fill, t));
                    }
                    if let Some(stroke) = stroke {
                        el = el.border_1().border_color(paint_color(stroke.paint, t));
                    }
                    surface = surface.child(el);
                }
                Item::Text {
                    at,
                    text,
                    size,
                    bold,
                    paint,
                    ..
                } => {
                    let el = div()
                        .id(("sketch-text", n))
                        .absolute()
                        .left(px(at.x))
                        .top(px(at.y - size))
                        .text_size(px(*size))
                        .text_color(paint_color(*paint, t))
                        .when(*bold, |d| d.font_semibold())
                        .child(said(text.clone()));
                    surface = surface.child(el);
                }
                _ => {}
            }
        }
        surface
    }
}

impl Render for ItemTab {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if std::mem::take(&mut self.refocus) {
            window.focus(&self.focus_handle, cx);
        }
        if self.zoom_anim.is_some() {
            let this = cx.entity().downgrade();
            window.on_next_frame(move |_, cx| {
                if let Some(this) = this.upgrade() {
                    this.update(cx, |this, cx| this.tick_zoom_anim(cx));
                }
            });
        }
        let t = if cx.theme().is_dark() {
            &self.dark
        } else {
            &self.light
        }
        .clone();
        let (ink, muted, line) = (color(&t.ink), color(&t.ink_muted), color(&t.line));
        let crumbs = [self.project_name.clone(), self.title.clone()];
        let root = div()
            .id("item-tab")
            .holds_keyboard(&self.focus_handle)
            .on_key_down(cx.listener(Self::on_key))
            .size_full()
            .flex()
            .flex_col()
            .bg(color(&t.sidebar))
            .text_color(ink)
            .child(breadcrumb_bar(&crumbs, None, &t))
            .when_some(self.review.clone(), |root, s| {
                root.child(self.review_view(&s, &t, cx))
            })
            .when_some(self.integration.clone(), |root, s| {
                root.child(self.integration_view(&s, &t, cx))
            })
            .child(self.page_row(cx));
        // The page fades in when it changes: the animation id is keyed by
        // the page, so re-rendering the same page does not replay it.
        if self.page == ItemPage::Text {
            return root
                .child(fade_in(
                    "item-page-text",
                    div().size_full().child(self.text_page(&t, cx)),
                ))
                .into_any_element();
        }
        if self.page == ItemPage::Sketch {
            return root
                .child(fade_in(
                    "item-page-sketch",
                    div().size_full().child(self.sketch_page(&t, window, cx)),
                ))
                .into_any_element();
        }
        let root = root.child(self.schematic_tools(&t, cx));
        let Some(d) = &self.diagram else {
            return root
                .child(
                    div()
                        .p_3()
                        .text_sm()
                        .text_color(muted)
                        .child(said(self.catalog.tr("item-no-components"))),
                )
                .into_any_element();
        };
        let z = self.painted_zoom();
        let zoom_pct = self.zoom_percent();
        let count = |id: &str, n: usize| self.catalog.tr_with(id, &[("n", &n.to_string())]);
        let header = h_flex()
            .gap_3()
            .px_3()
            .py_1p5()
            .items_center()
            .bg(color(&t.raised))
            .border_b_1()
            .border_color(line)
            .text_xs()
            .text_color(muted)
            .child(said(count("item-count-components", d.components)))
            .child(said(count("item-count-boundaries", d.boundaries)))
            .child(said(count("item-count-flows", d.flows)))
            .child(div().flex_1())
            .child(
                h_flex()
                    .gap_1()
                    .items_center()
                    .child(
                        Button::new("item-zoom-out")
                            .ghost()
                            .xsmall()
                            .label("-")
                            .on_click(cx.listener(|this, _, _, cx| this.zoom_out(cx))),
                    )
                    .child(
                        Button::new("item-zoom-reset")
                            .ghost()
                            .xsmall()
                            .label(format!("{zoom_pct}%"))
                            .on_click(cx.listener(|this, _, _, cx| this.zoom_reset(cx))),
                    )
                    .child(
                        Button::new("item-zoom-in")
                            .ghost()
                            .xsmall()
                            .label("+")
                            .on_click(cx.listener(|this, _, _, cx| this.zoom_in(cx))),
                    ),
            );

        let lines: Vec<(Vec<Point>, Hsla, f32)> = d
            .list
            .items
            .iter()
            .filter_map(|i| match i {
                Item::Polyline { points, stroke } => Some((
                    points.clone(),
                    paint_color(stroke.paint, &t),
                    stroke.width.max(1.0),
                )),
                Item::Curve {
                    from,
                    c1,
                    c2,
                    to,
                    stroke,
                } => Some((
                    vec![*from, *c1, *c2, *to],
                    paint_color(stroke.paint, &t),
                    -stroke.width.max(1.0),
                )),
                _ => None,
            })
            .collect();
        let layer = canvas(
            move |_, _, _| {},
            move |bounds: Bounds<Pixels>, (), window, _| {
                let at =
                    |p: &Point| point(bounds.origin.x + px(p.x * z), bounds.origin.y + px(p.y * z));
                for (pts, col, w) in &lines {
                    let mut pb = PathBuilder::stroke(px((w.abs() * z).max(0.75)));
                    if *w < 0.0 && pts.len() == 4 {
                        pb.move_to(at(&pts[0]));
                        pb.cubic_bezier_to(at(&pts[3]), at(&pts[1]), at(&pts[2]));
                    } else if let Some((first, rest)) = pts.split_first() {
                        pb.move_to(at(first));
                        for p in rest {
                            pb.line_to(at(p));
                        }
                    }
                    if let Ok(path) = pb.build() {
                        window.paint_path(path, *col);
                    }
                }
            },
        )
        .size_full()
        .absolute()
        .top_0()
        .left_0();

        let mut surface = div()
            .relative()
            .w(px(d.size.w * z))
            .h(px(d.size.h * z))
            .child(layer);
        for (n, item) in d.list.items.iter().enumerate() {
            match item {
                Item::Rect {
                    rect,
                    fill,
                    stroke,
                    radius,
                    node,
                } => {
                    let mut el = div()
                        .absolute()
                        .left(px(rect.origin.x * z))
                        .top(px(rect.origin.y * z))
                        .w(px(rect.size.w * z))
                        .h(px(rect.size.h * z))
                        .rounded(px(*radius * z));
                    if let Some(f) = fill {
                        el = el.bg(paint_color(*f, &t));
                    }
                    if let Some(s) = stroke {
                        el = el.border_1().border_color(paint_color(s.paint, &t));
                    }
                    let picked = node
                        .and_then(|n| d.boxes.get(n as usize))
                        .is_some_and(|b| self.picked == Some(b.id));
                    surface = surface
                        .child(el.when(picked, |d| d.border_2().border_color(color(&t.accent))));
                }
                Item::Text {
                    at,
                    text,
                    size,
                    bold,
                    paint,
                    align,
                } => {
                    let mut el = div()
                        .id(("item-text", n))
                        .absolute()
                        .top(px((at.y - size) * z))
                        .text_size(px((*size * z).max(6.0)))
                        .text_color(paint_color(*paint, &t))
                        .child(said(text.clone()));
                    el = match align {
                        Align::Start => el.left(px(at.x * z)),
                        Align::End => el.right(px((d.size.w - at.x) * z)),
                    };
                    if *bold {
                        el = el.font_semibold();
                    }
                    surface = surface.child(el);
                }
                _ => {}
            }
        }
        for (n, item) in d.list.items.iter().enumerate() {
            let Item::Rect {
                rect,
                node: Some(b),
                ..
            } = item
            else {
                continue;
            };
            let at = *b as usize;
            let orig_rect = *rect;
            let mark = d.boxes.get(at).and_then(|b| self.base_mark(b.id));
            surface = surface.child(
                div()
                    .id(("item-hit", n))
                    .pressable()
                    .when_some(d.boxes.get(at), |el, b| el.aria_label(b.label.clone()))
                    .debug_selector(move || format!("item-hit-{at}"))
                    .absolute()
                    .left(px(rect.origin.x * z))
                    .top(px(rect.origin.y * z))
                    .w(px(rect.size.w * z))
                    .h(px(rect.size.h * z))
                    .cursor_pointer()
                    .when_some(mark, |el, mark| {
                        el.child(
                            div()
                                .absolute()
                                .bottom(px(2.))
                                .right(px(4.))
                                .text_xs()
                                .bg(color(&t.surface))
                                .text_color(color(&t.ink_muted))
                                .child(said(self.catalog.tr(mark.text_key()))),
                        )
                    })
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, ev: &MouseDownEvent, window, cx| {
                            this.suppress_click = false;
                            if this.page != ItemPage::Schematic
                                || this.is_read_only(cx)
                                || this.connecting.is_some()
                                || this.renaming.is_some()
                            {
                                return;
                            }
                            let Some(component) = this
                                .diagram
                                .as_ref()
                                .and_then(|d| d.boxes.get(at))
                                .map(|b| b.id)
                            else {
                                return;
                            };
                            window.focus(&this.focus_handle, cx);
                            this.drag = Some(BoxDrag {
                                component,
                                original_rect: orig_rect,
                                press: ev.position,
                                preview: None,
                            });
                        }),
                    )
                    .pressable()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if this.drag.as_ref().is_some_and(|d| d.preview.is_some())
                            || std::mem::take(&mut this.suppress_click)
                        {
                            return;
                        }
                        if this.connecting.is_some() {
                            this.connect_to(at, cx);
                        } else {
                            this.pick_box(at, cx);
                        }
                    })),
            );
        }
        if let Some(drag) = &self.drag
            && let Some(pos) = drag.preview
        {
            surface = surface.child(
                div()
                    .id("item-drag-preview")
                    .debug_selector(|| "item-drag-preview".to_owned())
                    .absolute()
                    .left(px(f32::from(pos.x) * z))
                    .top(px(f32::from(pos.y) * z))
                    .w(px(drag.original_rect.size.w * z))
                    .h(px(drag.original_rect.size.h * z))
                    .rounded(px(4.0 * z))
                    .border_2()
                    .border_dashed()
                    .border_color(color(&t.accent)),
            );
        }
        let threats = self.picked().map(|b| {
            let edit = self.edit_panel(&t, cx);
            let label = match &self.renaming {
                Some((ElementRef::Component(r), input, _)) if *r == b.id => {
                    div().child(Input::new(input).small()).into_any_element()
                }
                _ => div()
                    .text_sm()
                    .font_semibold()
                    .child(said(b.label.clone()))
                    .into_any_element(),
            };
            let rows = b.threats.iter().enumerate().map(|(i, (_, label))| {
                div()
                    .id(("item-threat", i))
                    .py_1()
                    .text_xs()
                    .border_b_1()
                    .border_color(line)
                    .cursor_pointer()
                    .child(said(label.clone()))
                    .pressable()
                    .on_click(
                        cx.listener(move |this, _, window, cx| this.open_threat(i, window, cx)),
                    )
            });
            div()
                .id("item-threats")
                .capture_key_down(cx.listener(|this, ev: &KeyDownEvent, _, cx| {
                    if this.renaming.is_some() && ev.keystroke.key == "escape" {
                        this.cancel_rename(cx);
                        cx.stop_propagation();
                    }
                }))
                .w(px(280.))
                .h_full()
                .flex_shrink_0()
                .overflow_y_scroll()
                .p_3()
                .bg(color(&t.raised))
                .border_l_1()
                .border_color(line)
                .child(label)
                .child(
                    div().text_xs().text_color(muted).child(said(
                        self.catalog
                            .tr_with("overview-threats", &[("n", &b.threats.len().to_string())]),
                    )),
                )
                .children(rows)
                .child(edit)
        });
        let me = cx.entity();
        let measure = canvas(
            move |bounds: Bounds<Pixels>, _, cx| {
                let (w, h) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
                let me = me.clone();
                cx.defer(move |cx| me.update(cx, |t, cx| t.measured(w - 24.0, h - 24.0, cx)));
            },
            |_, (), _, _| {},
        )
        .absolute()
        .inset_0();
        let page = root.child(header).child(
            h_flex()
                .relative()
                .child(measure)
                .flex_1()
                .w_full()
                .min_h_0()
                .child(
                    div()
                        .id("item-canvas")
                        .debug_selector(|| "item-canvas".to_owned())
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .overflow_scroll()
                        .p_3()
                        .on_pinch(cx.listener(|this, ev: &gpui::PinchEvent, _, cx| {
                            this.zoom_by_pinch(ev.delta, cx);
                            cx.stop_propagation();
                        }))
                        .on_scroll(cx.listener(|this, ev: &gpui::ScrollEvent, _, cx| {
                            if ev.modifiers.control || ev.modifiers.secondary(cx) {
                                let d = ev.delta.pixel_delta(px(16.));
                                let delta = (f32::from(d.y) * 0.008).clamp(-0.15, 0.18);
                                this.zoom_by_pinch(delta, cx);
                                cx.stop_propagation();
                            }
                        }))
                        .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, _, cx| {
                            let Some(drag) = this.drag.as_mut() else {
                                return;
                            };
                            if ev.pressed_button != Some(MouseButton::Left) {
                                this.drag = None;
                                cx.notify();
                                return;
                            }
                            let scale = this.zoom.max(ITEM_ZOOM_MIN);
                            let dx = f32::from(ev.position.x - drag.press.x) / scale;
                            let dy = f32::from(ev.position.y - drag.press.y) / scale;
                            if drag.preview.is_some()
                                || (dx * scale).hypot(dy * scale) >= DRAG_THRESHOLD_PX
                            {
                                drag.preview = Some(ComponentPosition {
                                    x: clamp_coord(drag.original_rect.origin.x + dx),
                                    y: clamp_coord(drag.original_rect.origin.y + dy),
                                });
                                cx.notify();
                            }
                        }))
                        .on_mouse_up(
                            MouseButton::Left,
                            cx.listener(|this, _, _, cx| {
                                let Some(drag) = this.drag.take() else {
                                    return;
                                };
                                let Some(dest) = drag.preview else {
                                    return;
                                };
                                this.suppress_click = true;
                                let still_drawn = !this.is_read_only(cx)
                                    && this.diagram.as_ref().is_some_and(|d| {
                                        d.boxes.iter().any(|b| b.id == drag.component)
                                    });
                                let orig = ComponentPosition {
                                    x: clamp_coord(drag.original_rect.origin.x),
                                    y: clamp_coord(drag.original_rect.origin.y),
                                };
                                if still_drawn && dest != orig {
                                    this.set_component_position(drag.component, dest, cx);
                                }
                                cx.notify();
                            }),
                        )
                        .on_mouse_up_out(
                            MouseButton::Left,
                            cx.listener(|this, _, _, cx| {
                                if this.drag.take().is_some() {
                                    cx.notify();
                                }
                            }),
                        )
                        .child(surface),
                )
                .when_some(threats, |d, panel| d.child(panel)),
        );
        fade_in("item-page-schematic", page).into_any_element()
    }
}
