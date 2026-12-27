//! How fast the window is on the `typical` and `large` reference projects
//! (`docs/engineering-standards.md`, section 2):
//!
//! ```sh
//! cargo run --release -p aegis-workbench --example speed [-- typical|large]
//! ```
//!
//! Prints the median and the slowest time per action, from the call to the
//! drawn frame, without the GPU. macOS only, like `screenshots`.
#![forbid(unsafe_code)]

#[cfg(target_os = "macos")]
#[path = "../../aegis-model/benches/store_kit/mod.rs"]
mod store_kit;

#[cfg(not(target_os = "macos"))]
fn main() {
    eprintln!("speed needs macOS");
}

#[cfg(target_os = "macos")]
fn main() {
    mac::measure();
}

#[cfg(target_os = "macos")]
mod mac {
    use std::rc::Rc;
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    use aegis_client::commands::Edit;
    use aegis_client::explorer::{ExplorerKey, Folder, Owner};
    use aegis_client::i18n::{Catalog, Language};
    use aegis_client::settings::Appearance;
    use aegis_client::view::Selection;
    use aegis_model::Project;
    use aegis_workbench::app::{Workbench, apply_appearance, bind_all};
    use gpui::{
        AnyWindowHandle, App, AppContext as _, Entity, HeadlessAppContext, Window, px, size,
    };
    use gpui_component::Root;

    struct Bench {
        cx: HeadlessAppContext,
        window: AnyWindowHandle,
        wb: Entity<Workbench>,
    }

    impl Bench {
        /// Runs `f` and draws; `times` times.
        fn time(
            &mut self,
            name: &str,
            times: usize,
            mut f: impl FnMut(usize, &Entity<Workbench>, &mut Window, &mut App),
        ) {
            let mut all: Vec<Duration> = (0..times)
                .map(|n| {
                    let wb = self.wb.clone();
                    let start = Instant::now();
                    self.cx
                        .update_window(self.window, |_, window, cx| f(n, &wb, window, cx))
                        .expect("the window is open");
                    self.cx
                        .update_window(self.window, |_, window, cx| window.draw(cx).clear(cx))
                        .expect("the window draws");
                    start.elapsed()
                })
                .collect();
            self.cx.run_until_parked();
            all.sort();
            let ms = |d: Duration| d.as_secs_f64() * 1000.;
            let (mid, max) = (all[all.len() / 2], all[all.len() - 1]);
            println!("{name:<44} {:>8.1} ms {:>8.1} ms", ms(mid), ms(max));
        }

        fn page(&mut self, name: &str, key: ExplorerKey) {
            self.time(&format!("{name}: open"), 1, |_, wb, window, cx| {
                wb.update(cx, |w, cx| w.open(key, window, cx));
            });
            self.time(&format!("{name}: draw all"), 9, |_, _, window, _| {
                window.refresh();
            });
        }
    }

    pub fn measure() {
        let methodology = crate::store_kit::methodology();
        let only = std::env::args().nth(1);
        for (name, build) in [
            ("typical", crate::store_kit::typical as fn(&_) -> Project),
            ("large", crate::store_kit::large),
        ] {
            if only.as_ref().is_some_and(|o| o != name) {
                continue;
            }
            println!("\n{name:<44} {:>11} {:>11}", "median", "slowest");
            run(build(&methodology));
        }
    }

    fn run(project: Project) {
        let text = gpui_platform::current_platform(true).text_system();
        let mut cx = HeadlessAppContext::with_platform(
            text,
            Arc::new(gpui_kit_assets::AllAssets),
            gpui_platform::current_headless_renderer,
        );
        cx.allow_parking();
        cx.update(|cx| {
            gpui_component::init(cx);
            cx.set_reduce_motion(true);
            bind_all(cx);
        });
        let asset = project.assets().next().expect("an asset").1;
        let threat = project.threat_scenarios().next().expect("a threat").1;
        let tree = project.attack_trees().next().map(|(_, id, _)| id);
        let mut wb = None;
        let window = cx
            .open_window(size(px(1400.), px(900.)), |window, cx| {
                apply_appearance(Appearance::Light, window, cx);
                let catalog = Rc::new(Catalog::load(Language::En));
                let w = cx.new(|cx| Workbench::new(catalog, Appearance::Light, None, window, cx));
                wb = Some(w.clone());
                cx.new(|cx| Root::new(w, window, cx))
            })
            .expect("a window");
        let wb = wb.expect("a workbench");
        let mut b = Bench {
            cx,
            window: window.into(),
            wb,
        };
        let mut project = Some(project);
        b.time("show the project", 1, |_, wb, window, cx| {
            let p = project.take().expect("once");
            wb.update(cx, |w, cx| w.show_project(p, "Large", None, window, cx));
        });
        let folder = |f| ExplorerKey::Folder(Owner::Project, f);
        b.page("overview", folder(Folder::Overview));
        b.time("overview: draw the frame only", 9, |_, wb, _, cx| {
            wb.update(cx, |_, cx| cx.notify());
        });
        b.page("assets", folder(Folder::Assets));
        b.page("damage", folder(Folder::Damage));
        b.page("threats", folder(Folder::Threats));
        b.time("threats: arrow down", 9, |_, wb, window, cx| {
            let table = wb.read(cx).table_tab(folder(Folder::Threats));
            table.expect("threats").update(cx, |t, cx| {
                t.handle_grid_key("down", false, window, cx);
            });
        });
        b.page("risks", folder(Folder::Risks));
        b.time("choose a threat, then an asset", 9, |n, wb, _, cx| {
            let sel = if n % 2 == 0 {
                Selection::Threat(threat)
            } else {
                Selection::Asset(asset)
            };
            wb.update(cx, |w, cx| w.select_element(Some(sel), cx));
        });
        b.time("rename an asset", 5, |n, wb, _, cx| {
            let name = format!("Asset renamed {n}");
            let edit = Edit::RenameAsset { asset, name };
            wb.update(cx, |w, cx| w.apply_edit(&edit, cx));
        });
        if let Some(tree) = tree {
            b.page(
                "attack tree",
                ExplorerKey::Element(Owner::Project, Folder::Trees, Selection::Tree(tree)),
            );
        }
        b.time("explorer: open all folders", 1, |_, wb, _, cx| {
            wb.update(cx, |w, cx| w.expand_all_explorer(cx));
        });
        b.time("explorer all open: draw all", 5, |_, _, window, _| {
            window.refresh();
        });
    }
}
