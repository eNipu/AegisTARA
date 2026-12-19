//! The release test on this computer (job 241): one TARA from a new
//! workspace folder, through the window's own commands, to the PDF and
//! Excel reports in English and Japanese. The server half is
//! `aegis-client/tests/release_e2e_server.rs`.
#![cfg(any(target_os = "macos", target_os = "windows"))]

#[path = "../../aegis-client/tests/common/release_tara.rs"]
mod release_tara;

use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use aegis_client::commands::Edit;
use aegis_client::i18n::{Catalog, Language};
use aegis_client::license_file::now_secs;
use aegis_client::report::{ExportKind, ReportLanguage};
use aegis_client::settings::Appearance;
use aegis_license::{Issuer, License, TrustedKeys};
use aegis_model::Project;
use aegis_workbench::app::{
    ReportsTab, Shell, StartConfig, StartScreen, Workbench, apply_appearance, bind_all,
};
use gpui::{App, Entity, TestAppContext, VisualTestContext};
use release_tara::Driver;

const DAY: u64 = 86_400;

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("aegis-release-e2e-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    dir
}

/// A license valid for a month, written to `<dir>/license.json`, and the
/// keys that trust it.
fn license(dir: &Path) -> (PathBuf, TrustedKeys) {
    let (pkcs8, public) = Issuer::generate().expect("key");
    let issuer = Issuer::from_pkcs8(&pkcs8).expect("issuer");
    let now = now_secs();
    let record = License {
        version: 1,
        id: "release-test".into(),
        kid: "test".into(),
        customer: "Release Test".into(),
        seats: 1,
        issued_at: now - DAY,
        expires_at: now + 30 * DAY,
        grace_days: 0,
        features: vec!["core".into()],
    };
    fs::create_dir_all(dir).expect("dir");
    let path = dir.join("license.json");
    fs::write(&path, issuer.sign(&record).expect("signed")).expect("write");
    let keys = TrustedKeys::single("test", public).expect("keys");
    (path, keys)
}

struct Window<'a> {
    shell: Entity<Shell>,
    cx: &'a mut VisualTestContext,
}

fn open<'a>(cx: &'a mut TestAppContext, keys: TrustedKeys, dir: &Path) -> Window<'a> {
    cx.update(|cx| {
        gpui_component::init(cx);
        bind_all(cx);
    });
    let config = StartConfig {
        catalog: Rc::new(Catalog::load(Language::En)),
        appearance: Appearance::Light,
        settings_path: Some(dir.join("settings.json")),
        keys,
        server: None,
    };
    let (shell, cx) = cx.add_window_view(|window, cx| {
        apply_appearance(Appearance::Light, window, cx);
        Shell::new(config, window, cx)
    });
    cx.update(|window, cx| window.draw(cx).clear(cx));
    Window { shell, cx }
}

impl Window<'_> {
    fn start(&mut self) -> Entity<StartScreen> {
        let shell = self.shell.clone();
        self.cx
            .update(|_, cx| shell.read(cx).start_screen().cloned())
            .expect("start screen")
    }

    /// The start screen's error while the start screen is shown.
    fn start_error(&mut self) -> Option<String> {
        if self.workbench().is_some() {
            return None;
        }
        let start = self.start();
        self.cx
            .update(|_, cx| start.read(cx).error().map(str::to_owned))
    }

    fn workbench(&mut self) -> Option<Entity<Workbench>> {
        let shell = self.shell.clone();
        self.cx.update(|_, cx| shell.read(cx).workbench().cloned())
    }

    /// Reads the shown workbench; panics when none is shown.
    fn wb<R>(&mut self, f: impl FnOnce(&Workbench, &App) -> R) -> R {
        let wb = self.workbench().expect("workbench");
        self.cx.update(|_, cx| f(wb.read(cx), cx))
    }

    /// Fills the start screen with `folder` and `license`, then presses
    /// New workspace or Open.
    fn start_with(&mut self, folder: &Path, license: &Path, create: bool) {
        let start = self.start();
        start.update_in(self.cx, |s, window, cx| {
            s.set_folder(folder, window, cx);
            s.set_license_path(license, window, cx);
            if create {
                s.set_rules("iso21434-r155", cx);
                s.create_local(cx);
            } else {
                s.open_local(cx);
            }
        });
        self.cx.run_until_parked();
    }

    fn run(&mut self, id: &str) {
        let wb = self.workbench().expect("workbench");
        wb.update_in(self.cx, |w, window, cx| w.run(id, window, cx));
        self.cx.run_until_parked();
    }

    fn digest(&mut self) -> String {
        self.project().snapshot_digest().expect("digest")
    }

    fn reports(&mut self) -> Entity<ReportsTab> {
        self.run("show-reports");
        self.wb(|w, _| w.reports_tab().cloned())
            .expect("reports tab")
    }

    /// Exports `kind` from the Reports tab, picking `path` in the save
    /// dialog, and returns the file.
    fn export(&mut self, tab: &Entity<ReportsTab>, kind: ExportKind, path: &Path) -> Vec<u8> {
        tab.update_in(self.cx, |t, window, cx| t.export(kind, window, cx));
        self.cx.run_until_parked();
        let picked = path.to_path_buf();
        self.cx.simulate_new_path_selection(move |_| Some(picked));
        self.cx.run_until_parked();
        let name = path.file_name().expect("name").to_string_lossy();
        let note = self.wb(|w, _| w.note().map(str::to_owned));
        assert_eq!(note, Some(format!("Exported {name}")));
        fs::read(path).expect("exported file")
    }
}

impl Driver for Window<'_> {
    fn edit(&mut self, edit: Edit) {
        let wb = self.workbench().expect("workbench");
        let applied = wb.update(self.cx, |w, cx| w.apply_edit(&edit, cx));
        self.cx.run_until_parked();
        let note = self.wb(|w, _| w.note().map(str::to_owned));
        assert!(applied, "the workbench refused {edit:?}: {note:?}");
    }

    fn project(&mut self) -> Project {
        self.wb(|w, _| w.workspace().project().clone())
    }
}

#[gpui::test]
fn one_tara_from_a_new_folder_to_reports_in_english_and_japanese(cx: &mut TestAppContext) {
    let root = scratch("local");
    let folder = root.join("Telematics TARA");
    let (lic, keys) = license(&root);
    let mut w = open(cx, keys, &root);

    // New workspace from the start screen, with the ISO/SAE 21434 rules.
    w.start_with(&folder, &lic, true);
    assert_eq!(w.start_error(), None);
    assert_eq!(
        w.wb(|w, _| w.folder().map(Path::to_path_buf)),
        Some(folder.clone())
    );
    assert_eq!(w.wb(|w, _| w.read_only().map(str::to_owned)), None);

    // The whole TARA, step by step.
    let tara = release_tara::build(&mut w);
    release_tara::check(&w.project(), &tara);
    assert!(w.wb(|w, _| w.has_unsaved_changes()));

    // Undo takes the last step back, redo brings it again.
    let built = w.digest();
    w.run("undo");
    let undone = w.project();
    let flash = undone
        .threat_scenarios()
        .find(|(_, id, _)| *id == tara.flash)
        .map(|(_, _, t)| t.claim());
    assert_eq!(flash, Some(None), "undo removed the claim of the threat");
    w.run("redo");
    assert_eq!(w.digest(), built);

    // Save, back to Start, open the folder again: the same project and the
    // same risks.
    w.run("save");
    assert!(!w.wb(|w, _| w.has_unsaved_changes()));
    let risks = w.wb(|w, cx| w.status_snapshot(cx).risk_pills);
    let numbers = release_tara::risks(&w.project(), &tara);
    w.run("back-to-start");
    assert!(!w.cx.has_pending_prompt(), "nothing left to save");
    assert!(w.workbench().is_none());
    w.start_with(&folder, &lic, false);
    assert_eq!(w.start_error(), None);
    let reopened = w.project();
    release_tara::check(&reopened, &tara);
    assert_eq!(w.digest(), built);
    assert_eq!(release_tara::risks(&reopened, &tara), numbers);
    assert_eq!(w.wb(|w, cx| w.status_snapshot(cx).risk_pills), risks);

    // PDF and Excel reports in English and Japanese from the Reports tab.
    let tab = w.reports();
    let mut files = Vec::new();
    for (language, tag) in [
        (ReportLanguage::English, "en"),
        (ReportLanguage::Japanese, "ja"),
    ] {
        tab.update(w.cx, |t, cx| t.set_language(language, cx));
        let pdf = w.export(
            &tab,
            ExportKind::ReportPdf,
            &root.join(format!("tara-{tag}.pdf")),
        );
        let xlsx = w.export(
            &tab,
            ExportKind::ReportXlsx,
            &root.join(format!("tara-{tag}.xlsx")),
        );
        files.push((pdf, xlsx));
    }
    let [(en_pdf, en_xlsx), (ja_pdf, ja_xlsx)] = <[_; 2]>::try_from(files).expect("two languages");
    // The GUI runners have no poppler; the server half reads the PDF text on CI.
    release_tara::check_reports((&en_pdf, &en_xlsx), (&ja_pdf, &ja_xlsx), false);

    let _ = fs::remove_dir_all(&root);
}
