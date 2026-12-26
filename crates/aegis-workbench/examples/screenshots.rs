//! Renders the app's screens to PNG files, without showing a window:
//!
//! ```sh
//! cargo run -p aegis-workbench --example screenshots -- <folder> [en|ja] [light|dark]
//! ```
//!
//! For looking at a change, and for the pictures of the manual, the README and
//! the website (`docs/manual/capture.md`). The report names the user of the
//! computer: set `USER` to a name that may be published. macOS only: GPUI has
//! no offscreen renderer on Windows.
#![forbid(unsafe_code)]

#[cfg(not(target_os = "macos"))]
fn main() {
    eprintln!("screenshots need macOS");
}

#[cfg(target_os = "macos")]
fn main() {
    let mut args = std::env::args().skip(1);
    let dir = std::path::PathBuf::from(args.next().expect("a folder for the pictures"));
    let language = args.next().unwrap_or_else(|| "en".into());
    let appearance = args.next().unwrap_or_else(|| "light".into());
    std::fs::create_dir_all(&dir).expect("the folder can be made");
    mac::shoot(&dir, &language, &appearance);
}

#[cfg(target_os = "macos")]
mod mac {
    use std::path::Path;
    use std::rc::Rc;
    use std::sync::Arc;

    use aegis_client::explorer::{ExplorerKey, Folder, Owner};
    use aegis_client::i18n::{Catalog, Language};
    use aegis_client::provider::memory_secrets;
    use aegis_client::settings::Appearance;
    use aegis_client::view::Selection;
    use aegis_client::what_if::Pick;
    use aegis_license::TrustedKeys;
    use aegis_workbench::app::{
        ServerSetup, Shell, StartConfig, Workbench, apply_appearance, bind_all,
    };
    use gpui::{
        AnyWindowHandle, AppContext as _, Context, Entity, HeadlessAppContext, Window, px, size,
    };
    use gpui_component::{Root, WindowExt as _};

    /// The start screen with all its examples.
    const START_HEIGHT: f32 = 1500.;

    struct Camera<'a> {
        cx: HeadlessAppContext,
        window: AnyWindowHandle,
        shell: Entity<Shell>,
        dir: &'a Path,
        count: usize,
    }

    impl Camera<'_> {
        fn shot(&mut self, name: &str) {
            // Panels settle over a few frames.
            for _ in 0..4 {
                self.cx.run_until_parked();
                self.cx
                    .update_window(self.window, |_, window, cx| window.draw(cx).clear(cx))
                    .expect("the window draws");
            }
            let image = self.cx.capture_screenshot(self.window).expect("a picture");
            self.count += 1;
            let path = self.dir.join(format!("{:02}-{name}.png", self.count));
            image.save(&path).expect("the picture is written");
            println!("{}", path.display());
        }

        fn shell(&mut self, f: impl FnOnce(&mut Shell, &mut Window, &mut Context<Shell>)) {
            let shell = self.shell.clone();
            self.cx
                .update_window(self.window, |_, window, cx| {
                    shell.update(cx, |s, cx| f(s, window, cx));
                })
                .expect("the window is open");
            self.cx.run_until_parked();
        }

        fn workbench<R>(
            &mut self,
            f: impl FnOnce(&mut Workbench, &mut Window, &mut Context<Workbench>) -> R,
        ) -> R {
            let shell = self.shell.clone();
            let res = self
                .cx
                .update_window(self.window, |_, window, cx| {
                    let wb = shell.read(cx).workbench().expect("a project").clone();
                    wb.update(cx, |w, cx| f(w, window, cx))
                })
                .expect("the window is open");
            self.cx.run_until_parked();
            res
        }
    }

    pub fn shoot(dir: &Path, language: &str, appearance: &str) {
        let text = gpui_platform::current_platform(true).text_system();
        let mut cx = HeadlessAppContext::with_platform(
            text,
            Arc::new(gpui_kit_assets::AllAssets),
            gpui_platform::current_headless_renderer,
        );
        cx.allow_parking();
        let appearance = match appearance {
            "dark" => Appearance::Dark,
            _ => Appearance::Light,
        };
        cx.update(|cx| {
            gpui_component::init(cx);
            // The hidden window's clock stands still, so a fade-in would never end.
            cx.set_reduce_motion(true);
            bind_all(cx);
        });
        // Never connects; without it the start screen has no server part.
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .expect("a runtime");
        let mut open = |height: f32| {
            let config = StartConfig {
                catalog: Rc::new(Catalog::load(Language::from_code(language))),
                appearance,
                settings_path: None,
                keys: TrustedKeys::vendor(),
                server: Some(ServerSetup {
                    runtime: runtime.handle().clone(),
                    secrets: memory_secrets(),
                    keep: None,
                }),
            };
            let mut shell = None;
            let window = cx
                .open_window(size(px(1400.), px(height)), |window, cx| {
                    apply_appearance(appearance, window, cx);
                    let s = cx.new(|cx| Shell::new(config, window, cx));
                    shell = Some(s.clone());
                    cx.new(|cx| Root::new(s, window, cx))
                })
                .expect("a window");
            (window.into(), shell.expect("a shell"))
        };
        // Tall enough for the whole start screen, then the usual size.
        let (tall, start) = open(START_HEIGHT);
        let (window, shell) = open(900.);
        let mut camera = Camera {
            cx,
            window: tall,
            shell: start,
            dir,
            count: 0,
        };
        camera.shot("start");
        (camera.window, camera.shell) = (window, shell);
        // The two figures of the manual that show the small sample.
        camera.shell(|s, _, cx| {
            let start = s.start_screen().expect("the start screen").clone();
            start.update(cx, |s, cx| s.open_sample(cx));
        });
        camera.shot("sample-overview");
        let tree = camera.workbench(|w, _, _| {
            let p = w.workspace().project();
            p.attack_trees().next().expect("a tree").1
        });
        camera.workbench(|w, window, cx| w.open_target(Selection::Tree(tree), window, cx));
        camera.shot("sample-tree");
        camera.workbench(|w, window, cx| w.run("back-to-start", window, cx));
        camera.shell(|s, _, cx| {
            let start = s.start_screen().expect("the start screen").clone();
            start.update(cx, |s, cx| s.open_demo(cx));
        });
        camera.shot("overview");
        // The pictures of the README and the website: few tabs, no lower panel.
        camera.workbench(|w, window, cx| w.run("toggle-bottom-dock", window, cx));
        let (tree, threat) = camera.workbench(|w, _, _| {
            let p = w.workspace().project();
            let (_, threat, t) = p.threat_scenarios().next().expect("a threat");
            let tree = t.attack_tree().and_then(|i| p.attack_tree_id(i));
            (tree.expect("a tree"), threat)
        });
        camera.workbench(|w, window, cx| w.open_target(Selection::Tree(tree), window, cx));
        camera.shot("tree");
        camera.workbench(|w, _, cx| w.select_element(Some(Selection::Threat(threat)), cx));
        camera.shot("inspector-threat");
        // The steps of the manual's first analysis, drawn on the demo.
        let asset = camera.workbench(|w, _, _| {
            let p = w.workspace().project();
            p.assets().next().expect("an asset").1
        });
        let pages = [
            ("guide-item", Folder::ItemDefinition),
            ("guide-asset", Folder::Assets),
            ("guide-risks", Folder::Risks),
        ];
        for (name, folder) in pages {
            camera.workbench(|w, window, cx| {
                w.open(ExplorerKey::Folder(Owner::Project, folder), window, cx);
                let picked = (folder == Folder::Assets).then_some(Selection::Asset(asset));
                w.select_element(picked, cx);
                if folder == Folder::Risks {
                    w.run("toggle-inspector", window, cx);
                }
            });
            camera.shot(name);
        }
        camera.workbench(|w, window, cx| w.run("toggle-inspector", window, cx));
        // The twist of the demo: the guards cannot be trusted.
        let (tab, guards) = camera.workbench(|w, window, cx| {
            w.run("show-what-if", window, cx);
            let (_, guards, _) = w
                .workspace()
                .project()
                .assumptions()
                .next()
                .expect("guards");
            (w.what_if_tab().expect("the tab").clone(), guards)
        });
        tab.update(&mut camera.cx, |t, cx| {
            t.toggle(Pick::Assumption(guards, false), cx);
        });
        camera.shot("what-if");
        // The museum has the box tested, and later tested again.
        for name in ["report", "retest"] {
            let file = format!("{name}-{language}.csv");
            let folder = concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../docs/manual/samples/findings"
            );
            let bytes = std::fs::read(format!("{folder}/{file}")).expect("the sample file");
            let tab = camera.workbench(|w, window, cx| {
                assert!(w.open_findings(&file, &bytes, window, cx));
                w.findings_tab().expect("the tab").clone()
            });
            tab.update(&mut camera.cx, |t, cx| t.toggle(0, cx));
            camera.shot(&format!("findings-{name}"));
            camera.workbench(|w, window, cx| assert!(w.apply_findings(window, cx)));
        }
        camera.workbench(|w, window, cx| {
            window.clear_notifications(cx);
            w.run("show-reports", window, cx);
        });
        camera.shot("report");
        camera.workbench(|w, window, cx| w.run("toggle-bottom-dock", window, cx));
        for (name, folder) in [
            ("item", Folder::ItemDefinition),
            ("configurations", Folder::Configurations),
            ("assets", Folder::Assets),
            ("harms", Folder::Damage),
            ("threats", Folder::Threats),
            ("controls", Folder::Controls),
            ("risks", Folder::Risks),
            ("goals", Folder::Goals),
            ("claims", Folder::Claims),
            ("settings", Folder::ProjectSettings),
        ] {
            camera.workbench(|w, window, cx| {
                w.open(ExplorerKey::Folder(Owner::Project, folder), window, cx);
            });
            camera.shot(name);
        }
        for command in [
            "show-summary",
            "show-traceability",
            "show-misuse-cases",
            "show-glossary-documents",
            "show-versions",
            "show-reviews",
            "show-figures",
            "palette",
        ] {
            camera.workbench(|w, window, cx| w.run(command, window, cx));
            camera.shot(command);
        }
    }
}
