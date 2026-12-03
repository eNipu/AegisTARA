use std::rc::Rc;
use std::time::{Duration, Instant};

use aegis_canvas::{GraphConfig, TraceGraph};
use aegis_client::i18n::Language;
use aegis_client::settings::Appearance;
use aegis_model::ThreatId;
use gpui::{AppContext as _, TestAppContext};

use super::{Catalog, Item, ScreenGraph, Selection, Workbench, point, px};
use crate::app::{apply_appearance, bind_all};

#[gpui::test]
fn traceability_frame_2000(cx: &mut TestAppContext) {
    const ROWS: usize = 500;
    const COLUMNS: usize = 5;
    const SAMPLES: usize = 100;
    const WARMUP: usize = 5;
    const SELECTED: u32 = 501;

    cx.update(|cx| {
        gpui_component::init(cx);
        bind_all(cx);
    });
    let catalog = Rc::new(Catalog::load(Language::En));
    let (wb, vcx) = cx.add_window_view(|window, cx| {
        apply_appearance(Appearance::Light, window, cx);
        Workbench::new(catalog, Appearance::Light, None, window, cx)
    });
    vcx.update(|window, cx| wb.update(cx, |w, cx| w.run("show-traceability", window, cx)));
    vcx.run_until_parked();
    let tab = vcx
        .read_entity(&wb, |w, _| w.trace_tab().cloned())
        .expect("active trace tab");
    let scroll = tab.update(vcx, |t, cx| {
        let titles = t.graph().titles.clone();
        let threats: Vec<ThreatId> = (0..ROWS)
            .map(|row| {
                format!("00000000-0000-7000-8000-{row:012x}")
                    .parse()
                    .expect("fixture UUID v7")
            })
            .collect();
        let mut boxes = Vec::with_capacity(COLUMNS * ROWS);
        let mut links = Vec::with_capacity((COLUMNS - 1) * ROWS);
        for column in 0..COLUMNS {
            for (row, &threat) in threats.iter().enumerate() {
                boxes.push((column, Selection::Threat(threat), format!("Chain {row}")));
                if column + 1 < COLUMNS {
                    let from = u32::try_from(column * ROWS + row).expect("fixture box index");
                    links.push((from, from + 500));
                }
            }
        }
        let graph = TraceGraph::new(
            titles.clone(),
            boxes
                .iter()
                .map(|(c, _, label)| (*c, label.clone()))
                .collect(),
            links,
            GraphConfig::default(),
        );
        assert_eq!(boxes.len(), 2_500);
        assert_eq!(
            graph
                .render(None)
                .items
                .iter()
                .filter(|item| matches!(item, Item::Curve { .. }))
                .count(),
            2_000
        );
        t.graph_view.graph = ScreenGraph {
            graph,
            titles,
            boxes,
        };
        t.graph_view.totals = vec![ROWS; COLUMNS];
        t.set_graph_mode(true, cx);
        t.graph_scroll.clone()
    });
    vcx.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
    });
    let graph_viewport = scroll.bounds();
    let max = scroll.max_offset().y;
    assert!(graph_viewport.size.height > px(0.));
    assert!(max > px(0.), "fixture must exceed the graph viewport");

    for (mode, selected) in [("unlit", None), ("lit", Some(SELECTED))] {
        if let Some(selected) = selected {
            tab.update(vcx, |t, cx| t.light_box(selected, cx));
        }
        vcx.read_entity(&tab, |t, _| assert_eq!(t.lit_box(), selected));
        vcx.update(|window, cx| {
            let mut samples = Vec::with_capacity(SAMPLES);
            for i in 0..WARMUP + SAMPLES {
                let previous = scroll.offset();
                let fraction = (i + 1) as f32 / (WARMUP + SAMPLES + 1) as f32;
                let offset = point(px(0.), max * -fraction);
                scroll.set_offset(offset);
                window.refresh();
                let start = Instant::now();
                window.draw(cx).clear(cx);
                let elapsed = start.elapsed();
                assert_eq!(scroll.offset(), offset);
                assert_ne!(scroll.offset(), previous);
                if i >= WARMUP {
                    samples.push(elapsed);
                }
            }
            samples.sort_unstable();
            let p50 = samples[SAMPLES / 2 - 1];
            let p95 = samples[SAMPLES * 95 / 100 - 1];
            let viewport = window.viewport_size();
            println!(
                "{mode}: headless CPU draw (excludes GPU presentation), window {} × {}, graph {} × {}, {} samples, p50 {:.3} ms, p95 {:.3} ms, meets 16 ms: {}",
                viewport.width,
                viewport.height,
                graph_viewport.size.width,
                graph_viewport.size.height,
                samples.len(),
                p50.as_secs_f64() * 1_000.0,
                p95.as_secs_f64() * 1_000.0,
                p95 <= Duration::from_millis(16),
            );
        });
    }
}
