//! The Updates page of App settings and the `check-for-updates` command
//! (job 233, slice 233b): there for every user, quiet without an address,
//! nothing fetched until the user asks, a real check and download from a
//! loopback server with a signed manifest, and the address saved from the
//! page.
#![cfg(any(target_os = "macos", target_os = "windows"))]

use std::fs;
use std::io::{Read as _, Write as _};
use std::net::TcpListener;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use aegis_client::app_settings::Category;
use aegis_client::i18n::{Catalog, Language};
use aegis_client::provider::memory_secrets;
use aegis_client::settings::{Appearance, Settings};
use aegis_client::update_panel::{UpdatePanel, UpdatePhase};
use aegis_client::updates::{DownloadDir, UpdateChecker, platform_name};
use aegis_license::{Artifact, Issuer, Manifest, TrustedKeys, Version};
use aegis_workbench::app::{
    AppSettingsView, OpenAppSettings, ServerSetup, Shell, StartConfig, Workbench, apply_appearance,
    bind_all,
};
use gpui::{AppContext as _, Context, Entity, TestAppContext, VisualTestContext};
use tokio::runtime::{Builder, Runtime};

/// The published SHA-256 of `abc`.
const ABC_SHA256: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

fn runtime() -> Runtime {
    Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .expect("runtime")
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("aegis-update-view-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    dir
}

/// A plain HTTP server on loopback: `GET /m` gives a manifest for release
/// 9.1.0 signed by a fresh key, `GET /setup.deb` gives `abc`, anything else
/// 404. Returns the port, the request count and the checker that trusts
/// the key.
fn update_server() -> (u16, Arc<AtomicUsize>, Arc<UpdateChecker>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let port = listener.local_addr().expect("addr").port();
    let (pkcs8, public) = Issuer::generate().expect("key");
    let issuer = Issuer::from_pkcs8(&pkcs8).expect("issuer");
    let manifest = issuer
        .sign_manifest(&Manifest {
            version: 1,
            kid: "upd".into(),
            release: "9.1.0".into(),
            published_at: 1_800_000_000,
            artifacts: vec![Artifact {
                platform: platform_name(),
                url: format!("https://127.0.0.1:{port}/setup.deb"),
                sha256: ABC_SHA256.into(),
                bytes: 3,
            }],
            notes: String::new(),
        })
        .expect("signs");
    let count = Arc::new(AtomicUsize::new(0));
    let seen = Arc::clone(&count);
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            seen.fetch_add(1, Ordering::SeqCst);
            let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
            let mut head = Vec::new();
            let mut buf = [0u8; 1024];
            while !head.windows(4).any(|w| w == b"\r\n\r\n") {
                match stream.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => head.extend_from_slice(&buf[..n]),
                }
                // Not plain HTTP (a TLS hello): answer 404 and close.
                if !head.starts_with(b"G") {
                    break;
                }
            }
            let text = String::from_utf8_lossy(&head);
            let (status, body): (&str, &[u8]) = if text.starts_with("GET /m ") {
                ("200 OK", manifest.as_bytes())
            } else if text.starts_with("GET /setup.deb ") {
                ("200 OK", b"abc")
            } else {
                ("404 Not Found", b"")
            };
            let reply = format!(
                "HTTP/1.1 {status}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
                body.len()
            );
            let _ = stream.write_all(reply.as_bytes());
            let _ = stream.write_all(body);
            let _ = stream.flush();
        }
    });
    let checker = Arc::new(UpdateChecker::new(
        TrustedKeys::single("upd", public).expect("key"),
        Version::parse("0.1.0").expect("version"),
        platform_name(),
    ));
    (port, count, checker)
}

struct Window<'a> {
    shell: Entity<Shell>,
    cx: &'a mut VisualTestContext,
    dir: PathBuf,
}

fn open<'a>(cx: &'a mut TestAppContext, rt: &Runtime, name: &str) -> Window<'a> {
    cx.update(|cx| {
        gpui_component::init(cx);
        bind_all(cx);
    });
    let dir = scratch(name);
    let config = StartConfig {
        catalog: Rc::new(Catalog::load(Language::En)),
        appearance: Appearance::Light,
        settings_path: Some(dir.join("settings.json")),
        keys: TrustedKeys::vendor(),
        server: Some(ServerSetup {
            runtime: rt.handle().clone(),
            secrets: memory_secrets(),
            keep: None,
        }),
    };
    let (shell, cx) = cx.add_window_view(|window, cx| {
        apply_appearance(Appearance::Light, window, cx);
        Shell::new(config, window, cx)
    });
    cx.update(|window, cx| window.draw(cx).clear(cx));
    Window { shell, cx, dir }
}

impl Drop for Window<'_> {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

impl Window<'_> {
    fn workbench(&mut self) -> Option<Entity<Workbench>> {
        let shell = self.shell.clone();
        self.cx.update(|_, cx| shell.read(cx).workbench().cloned())
    }

    fn pump(&mut self) {
        let shell = self.shell.clone();
        shell.update_in(self.cx, |s, window, cx| s.pump(window, cx));
        self.cx.run_until_parked();
    }

    fn until(&mut self, what: &str, ready: impl Fn(&mut Self) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            self.pump();
            if ready(self) {
                return;
            }
            assert!(
                Instant::now() < deadline,
                "timed out waiting for: {what}; phase: {:?}",
                self.phase()
            );
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn run(&mut self, id: &str) {
        let wb = self.workbench().expect("workbench");
        wb.update_in(self.cx, |w, window, cx| w.run(id, window, cx));
        self.cx.run_until_parked();
    }

    fn set_panel(&mut self, panel: UpdatePanel) {
        let shell = self.shell.clone();
        let updates = self.cx.update(|_, cx| shell.read(cx).updates().clone());
        updates.update(self.cx, |u, cx| u.set_panel(panel, cx));
        self.cx.run_until_parked();
    }

    fn phase(&mut self) -> UpdatePhase {
        let shell = self.shell.clone();
        self.cx.update(|_, cx| {
            let updates = shell.read(cx).updates().clone();
            updates.read(cx).panel().phase().clone()
        })
    }

    fn with_settings<R>(
        &mut self,
        f: impl FnOnce(&mut AppSettingsView, &mut gpui::Window, &mut Context<AppSettingsView>) -> R,
    ) -> R {
        let shell = self.shell.clone();
        let (handle, view) = self.cx.update(|_, cx| {
            let s = shell.read(cx);
            (s.app_settings_window(), s.app_settings().cloned())
        });
        let (handle, view) = (
            handle.expect("settings window"),
            view.expect("settings view"),
        );
        let out = self
            .cx
            .update_window(handle, |_, window, cx| {
                view.update(cx, |v, cx| f(v, window, cx))
            })
            .expect("settings window open");
        self.cx.run_until_parked();
        out
    }

    fn open_settings(&mut self) {
        self.cx.dispatch_action(OpenAppSettings);
        self.cx.run_until_parked();
    }
}

fn has(lines: &[String], text: &str) -> bool {
    lines.iter().any(|l| l.contains(text))
}

#[gpui::test]
fn the_updates_page_is_there_for_everyone_and_quiet_without_an_address(cx: &mut TestAppContext) {
    let rt = runtime();
    let (_, count, checker) = update_server();
    let mut w = open(cx, &rt, "quiet");
    let scratch = w.dir.join("downloads");
    w.set_panel(UpdatePanel::with_parts(
        "",
        checker,
        DownloadDir::Folder(scratch),
    ));
    w.open_settings();
    let categories = w.with_settings(|v, _, _| v.categories());
    assert_eq!(
        categories,
        vec![
            Category::Accounts,
            Category::License,
            Category::Updates,
            Category::Appearance,
            Category::Language,
            Category::Keymap,
            Category::Editor,
            Category::AiProviders,
            Category::Developer,
        ]
    );
    let lines = w.with_settings(|v, _, cx| {
        v.select(Category::Updates, cx);
        v.update_lines(cx)
    });
    assert!(has(&lines, "never checks for updates"), "{lines:?}");
    w.with_settings(|v, _, cx| v.check_updates(cx));
    w.pump();
    assert_eq!(w.phase(), UpdatePhase::Idle);
    assert_eq!(count.load(Ordering::SeqCst), 0);
}

#[gpui::test]
fn nothing_is_fetched_until_the_user_asks(cx: &mut TestAppContext) {
    let rt = runtime();
    let (port, count, checker) = update_server();
    let mut w = open(cx, &rt, "asks");
    let scratch = w.dir.join("downloads");
    w.set_panel(UpdatePanel::with_parts(
        &format!("http://127.0.0.1:{port}/m"),
        checker,
        DownloadDir::Folder(scratch),
    ));
    w.open_settings();
    w.with_settings(|v, _, cx| v.select(Category::Updates, cx));
    for _ in 0..5 {
        w.pump();
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(count.load(Ordering::SeqCst), 0);
    assert_eq!(w.phase(), UpdatePhase::Idle);
}

#[gpui::test]
fn the_command_checks_and_a_failed_download_saves_nothing(cx: &mut TestAppContext) {
    let rt = runtime();
    let (port, _count, checker) = update_server();
    let mut w = open(cx, &rt, "command");
    let scratch = w.dir.join("downloads");
    w.set_panel(UpdatePanel::with_parts(
        &format!("http://127.0.0.1:{port}/m"),
        checker,
        DownloadDir::Folder(scratch.clone()),
    ));
    let shell = w.shell.clone();
    let start = w.cx.update(|_, cx| shell.read(cx).start_screen().cloned());
    start
        .expect("start screen")
        .update(w.cx, |s, cx| s.open_sample(cx));
    w.cx.run_until_parked();
    assert!(w.workbench().is_some());

    w.run("check-for-updates");
    let category = w.with_settings(|v, _, _| v.category());
    assert_eq!(category, Category::Updates);
    w.until(
        "offer",
        |w| matches!(w.phase(), UpdatePhase::Available(offer) if offer.release == "9.1.0"),
    );

    // A signed manifest only names `https://` installers, and this test
    // has no TLS server (no TLS dependency in the workbench), so the
    // download fails and must leave nothing behind (see build.md).
    w.with_settings(|v, _, cx| v.download_update(cx));
    w.until("download ended", |w| {
        matches!(w.phase(), UpdatePhase::DownloadFailed { .. })
    });
    assert!(
        !scratch
            .join(format!("AegisTARA-9.1.0-{}.deb", platform_name()))
            .exists()
    );
    let lines = w.with_settings(|v, _, cx| v.update_lines(cx));
    assert!(has(&lines, "Could not download the update"), "{lines:?}");
    assert!(!has(&lines, "does not run the installer"), "{lines:?}");
}

#[gpui::test]
fn the_address_is_saved_from_the_page(cx: &mut TestAppContext) {
    if std::env::var_os("AEGIS_UPDATE_URL").is_some_and(|v| !v.is_empty()) {
        return;
    }
    let rt = runtime();
    let mut w = open(cx, &rt, "address");
    let file = w.dir.join("settings.json");
    w.open_settings();
    let error = w.with_settings(|v, window, cx| {
        v.select(Category::Updates, cx);
        v.set_update_address("http://example.com/m", window, cx);
        v.save_update_address(window, cx);
        v.update_error().map(ToOwned::to_owned)
    });
    assert!(error.is_some());
    assert_ne!(Settings::load(&file).update_url, "http://example.com/m");

    let error = w.with_settings(|v, window, cx| {
        v.set_update_address("https://u.example/m", window, cx);
        v.save_update_address(window, cx);
        v.update_error().map(ToOwned::to_owned)
    });
    assert_eq!(error, None);
    assert_eq!(Settings::load(&file).update_url, "https://u.example/m");
}
