//! The start screen: two examples to look around in, the industry examples
//! ([`aegis_client::examples`]), a project folder and an optional
//! license file on this computer, Open and New workspace. The license is checked with
//! `read_license`; without one the folder opens in the Community edition
//! (ADR 0079). The folder is opened by the shell's workbench.

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use aegis_client::examples::EXAMPLES;
use aegis_client::i18n::Catalog;
use aegis_client::license_file::{LocalLicense, now_secs, read_license};
use aegis_client::provider::Secrets;
use aegis_client::settings::{Appearance, Settings, default_export_dir};
use aegis_license::TrustedKeys;
use aegis_model::Methodology;
use gpui::{
    AppContext as _, Context, Entity, EventEmitter, InteractiveElement as _, IntoElement,
    ParentElement as _, PathPromptOptions, Render, SharedString, StatefulInteractiveElement as _,
    Styled as _, Subscription, Window, div, px,
};
use gpui_component::ActiveTheme as _;
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::input::{Input, InputEvent, InputState};

use super::server::{ServerPane, choice};
use super::widgets::said;

/// Runtime and secret store for the company-server column.
#[derive(Clone)]
pub struct ServerSetup {
    /// Tokio runtime handle for server connections.
    pub runtime: tokio::runtime::Handle,
    /// Where remembered logins are kept.
    pub secrets: Secrets,
    /// Holds the app's runtime alive; tests pass `None` and own theirs.
    pub keep: Option<Arc<tokio::runtime::Runtime>>,
}

/// What the start screen and the shell around it share.
#[derive(Clone)]
pub struct StartConfig {
    /// The texts.
    pub catalog: Rc<Catalog>,
    /// The appearance the workbench starts with.
    pub appearance: Appearance,
    /// The settings file; `None` remembers nothing.
    pub settings_path: Option<PathBuf>,
    /// The keys a license file must be signed with.
    pub keys: TrustedKeys,
    /// Company server setup; `None` hides the server column.
    pub server: Option<ServerSetup>,
}

/// One set of analysis rules (a built-in methodology) offered for new work.
#[derive(Clone, Debug)]
pub struct RuleSet {
    /// The methodology key.
    pub key: String,
    /// Its name in the app's language.
    pub label: String,
}

impl AsRef<str> for RuleSet {
    fn as_ref(&self) -> &str {
        &self.label
    }
}

/// The built-in methodologies, named in the language of `catalog`.
pub(super) fn rule_sets(catalog: &Catalog) -> Vec<RuleSet> {
    Methodology::builtins()
        .map(|m| RuleSet {
            key: m.key().to_owned(),
            label: m.label_for_lang(catalog.language().code()).to_owned(),
        })
        .collect()
}

/// What the start screen asks the shell to do.
#[derive(Clone, Debug)]
pub enum StartEvent {
    /// Open the workspace in `folder` under `license`.
    Open {
        /// The project folder.
        folder: PathBuf,
        /// The checked license.
        license: LocalLicense,
    },
    /// Create a new workspace in `folder`, then open it under `license`.
    Create {
        /// The new project folder.
        folder: PathBuf,
        /// The checked license.
        license: LocalLicense,
        /// The key of the methodology the workspace uses.
        rules: String,
    },
    /// Open the in-memory sample; no license needed.
    Sample,
    /// Open the in-memory demo; no license needed.
    Demo,
    /// Open the industry example with this key, in memory; no license
    /// needed.
    Example(&'static str),
}

/// The start screen view.
pub struct StartScreen {
    config: StartConfig,
    server: Option<Entity<ServerPane>>,
    folder: Entity<InputState>,
    license_path: Entity<InputState>,
    error: Option<String>,
    license: Option<LocalLicense>,
    rule_sets: Vec<RuleSet>,
    /// Position in `rule_sets` of the rules for a new workspace.
    rules: usize,
    _subscriptions: [Subscription; 2],
}

impl EventEmitter<StartEvent> for StartScreen {}

/// What a Browse… button asks for.
#[derive(Clone, Copy)]
enum Pick {
    Folder,
    License,
}

impl StartScreen {
    /// The start screen, its fields filled from the remembered settings.
    pub fn new(
        config: &StartConfig,
        server: Option<Entity<ServerPane>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let settings = config
            .settings_path
            .as_deref()
            .map(Settings::load)
            .unwrap_or_default();
        let catalog = &config.catalog;
        let mut input = |placeholder: String, value: String, cx: &mut Context<Self>| {
            cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder(placeholder)
                    .default_value(value)
            })
        };
        let folder = input(catalog.tr("start-folder"), settings.standalone_folder, cx);
        let license_path = input(
            catalog.tr("start-license-optional"),
            settings.standalone_license,
            cx,
        );
        let enter = |this: &mut Self,
                     _: &Entity<InputState>,
                     ev: &InputEvent,
                     _: &mut Window,
                     cx: &mut Context<Self>| {
            if let InputEvent::PressEnter { .. } = ev {
                this.open_local(cx);
            }
        };
        let subscriptions = [
            cx.subscribe_in(&folder, window, enter),
            cx.subscribe_in(&license_path, window, enter),
        ];
        Self {
            config: config.clone(),
            server,
            folder,
            license_path,
            error: None,
            license: None,
            rule_sets: rule_sets(&config.catalog),
            rules: 0,
            _subscriptions: subscriptions,
        }
    }

    /// Puts `path` in the folder field.
    pub fn set_folder(&mut self, path: &Path, window: &mut Window, cx: &mut Context<Self>) {
        set_text(&self.folder, path, window, cx);
    }

    /// Puts `path` in the license field.
    pub fn set_license_path(&mut self, path: &Path, window: &mut Window, cx: &mut Context<Self>) {
        set_text(&self.license_path, path, window, cx);
    }

    /// Shows `error` below the buttons, or nothing with `None`.
    pub fn set_error(&mut self, error: Option<String>, cx: &mut Context<Self>) {
        self.error = error;
        cx.notify();
    }

    /// The error shown, if any.
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// The license checked last, if any.
    pub fn license(&self) -> Option<&LocalLicense> {
        self.license.as_ref()
    }

    /// The license file path in the field.
    pub fn license_file(&self, cx: &gpui::App) -> PathBuf {
        PathBuf::from(self.license_path.read(cx).value().trim())
    }

    /// The methodologies offered for a new workspace.
    pub fn rule_sets(&self) -> &[RuleSet] {
        &self.rule_sets
    }

    /// Picks the methodology with this key for a new workspace.
    pub fn set_rules(&mut self, key: &str, cx: &mut Context<Self>) {
        if let Some(i) = self.rule_sets.iter().position(|r| r.key == key) {
            self.rules = i;
            cx.notify();
        }
    }

    /// Moves the keyboard focus to the folder field.
    pub fn focus_folder(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.folder.update(cx, |f, cx| f.focus(window, cx));
    }

    /// The folder and the checked license (the Community edition when no file
    /// is named), or the error shown.
    fn checked(&mut self, cx: &mut Context<Self>) -> Option<(PathBuf, LocalLicense)> {
        let folder = self.folder.read(cx).value().trim().to_owned();
        let license_file = self.license_file(cx);
        let tr = |id: &str| self.config.catalog.tr(id);
        let res = if folder.is_empty() {
            Err(tr("start-needs-folder"))
        } else if license_file.as_os_str().is_empty() {
            Ok(LocalLicense::community())
        } else {
            read_license(
                &license_file,
                &self.config.keys,
                now_secs(),
                &self.config.catalog,
            )
        };
        let checked = match res {
            Ok(license) => {
                self.license = Some(license.clone());
                Some((PathBuf::from(folder), license))
            }
            Err(e) => {
                self.error = Some(e);
                None
            }
        };
        cx.notify();
        checked
    }

    /// Checks the license and asks to open the folder.
    pub fn open_local(&mut self, cx: &mut Context<Self>) {
        if let Some((folder, license)) = self.checked(cx) {
            self.error = None;
            cx.emit(StartEvent::Open { folder, license });
        }
    }

    /// Checks the license and asks to create a new workspace in the folder,
    /// which must be missing or an empty directory.
    pub fn create_local(&mut self, cx: &mut Context<Self>) {
        let Some((folder, license)) = self.checked(cx) else {
            return;
        };
        let empty = !folder.exists()
            || std::fs::read_dir(&folder).is_ok_and(|mut entries| entries.next().is_none());
        if empty {
            let Some(rules) = self.rule_sets.get(self.rules) else {
                return;
            };
            self.error = None;
            cx.emit(StartEvent::Create {
                folder,
                license,
                rules: rules.key.clone(),
            });
        } else {
            let path = folder.display().to_string();
            self.error = Some(
                self.config
                    .catalog
                    .tr_with("start-folder-not-empty", &[("path", &path)]),
            );
        }
        cx.notify();
    }

    /// Asks to open the in-memory sample.
    pub fn open_sample(&mut self, cx: &mut Context<Self>) {
        self.error = None;
        cx.emit(StartEvent::Sample);
    }

    /// Asks to open the in-memory demo.
    pub fn open_demo(&mut self, cx: &mut Context<Self>) {
        self.error = None;
        cx.emit(StartEvent::Demo);
    }

    /// Asks to open the industry example `key` in memory.
    pub fn open_example(&mut self, key: &'static str, cx: &mut Context<Self>) {
        self.error = None;
        cx.emit(StartEvent::Example(key));
    }

    /// Asks the OS for a folder or a license file and fills its field.
    fn browse(&mut self, pick: Pick, window: &mut Window, cx: &mut Context<Self>) {
        let folder = matches!(pick, Pick::Folder);
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: !folder,
            directories: folder,
            multiple: false,
            prompt: Some(self.config.catalog.tr("start-browse").into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await
                && let Some(p) = paths.first()
            {
                let _ = this.update_in(cx, |s, window, cx| match pick {
                    Pick::Folder => s.set_folder(p, window, cx),
                    Pick::License => s.set_license_path(p, window, cx),
                });
            }
        })
        .detach();
    }

    /// Asks the OS for a new folder, then creates the workspace there.
    fn prompt_new(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_new_path(&default_export_dir(), None);
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(path))) = rx.await {
                let _ = this.update_in(cx, |s, window, cx| {
                    s.set_folder(&path, window, cx);
                    s.create_local(cx);
                });
            }
        })
        .detach();
    }

    /// The license line: the Community edition while the field is empty, else
    /// who is licensed and for how long.
    fn license_text(&self, cx: &gpui::App) -> Option<String> {
        if self.license_file(cx).as_os_str().is_empty() {
            return Some(self.config.catalog.tr("start-license-community"));
        }
        let l = self.license.as_ref().filter(|l| !l.community)?;
        let days = l.days_left.unwrap_or(0).to_string();
        let args = [("customer", l.customer.as_str()), ("days", days.as_str())];
        let id = match (l.editing, l.grace) {
            (false, _) => "start-license-expired",
            (true, true) => "start-license-grace",
            (true, false) => "start-license-ok",
        };
        Some(self.config.catalog.tr_with(id, &args))
    }
}

fn set_text(input: &Entity<InputState>, path: &Path, window: &mut Window, cx: &mut gpui::App) {
    let text = path.display().to_string();
    input.update(cx, |i, cx| i.set_value(text, window, cx));
}

impl Render for StartScreen {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tr = |id: &str| SharedString::from(self.config.catalog.tr(id));
        let license_line = self.license_text(cx);
        let error = self.error.clone();
        let browse = |id: &'static str, pick: Pick, cx: &mut Context<Self>| {
            Button::new(id)
                .label(tr("start-browse"))
                .on_click(cx.listener(move |s, _, window, cx| s.browse(pick, window, cx)))
        };
        let row = |label: SharedString, input: &Entity<InputState>, button: Button| {
            div().flex().flex_col().gap_1().child(said(label)).child(
                div()
                    .flex()
                    .gap_2()
                    .child(div().flex_1().child(Input::new(input)))
                    .child(button),
            )
        };
        let folder_row = row(
            tr("start-folder"),
            &self.folder,
            browse("start-browse-folder", Pick::Folder, cx),
        );
        let license_row = row(
            tr("start-license"),
            &self.license_path,
            browse("start-browse-license", Pick::License, cx),
        );
        let open = Button::new("start-open")
            .primary()
            .label(tr("start-open"))
            .on_click(cx.listener(|s, _, _, cx| s.open_local(cx)));
        let new = Button::new("start-new")
            .label(tr("start-new"))
            .on_click(cx.listener(|s, _, window, cx| s.prompt_new(window, cx)));
        let rules = choice("start-rules", &self.rule_sets, self.rules, cx, |s, i| {
            s.rules = i;
        });
        let demo = Button::new("start-demo")
            .primary()
            .label(tr("start-demo"))
            .on_click(cx.listener(|s, _, _, cx| s.open_demo(cx)));
        let sample = Button::new("start-sample")
            .label(tr("start-sample"))
            .on_click(cx.listener(|s, _, _, cx| s.open_sample(cx)));
        let theme = cx.theme();
        let muted = theme.muted_foreground;
        let heading = |text: SharedString| div().text_lg().child(said(text));
        let hint = |text: SharedString| div().text_sm().text_color(muted).child(said(text));
        let example = |title: SharedString, about: SharedString, button: Button| {
            div()
                .flex_1()
                .min_w(px(0.))
                .flex()
                .flex_col()
                .justify_between()
                .gap_3()
                .p_4()
                .rounded_lg()
                .border_1()
                .border_color(theme.border)
                .bg(theme.sidebar)
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(heading(title))
                        .child(hint(about)),
                )
                .child(div().flex().child(button))
        };
        let examples = div()
            .flex()
            .flex_col()
            .gap_2()
            .child(hint(tr("start-try")))
            .child(
                div()
                    .flex()
                    .gap_4()
                    .child(example(
                        tr("start-demo-title"),
                        tr("start-demo-about"),
                        demo,
                    ))
                    .child(example(
                        tr("start-sample-title"),
                        tr("start-sample-about"),
                        sample,
                    )),
            );
        let language = self.config.catalog.language();
        let industry_cards = EXAMPLES.iter().filter_map(|e| {
            let card = e.card(language).ok()?;
            let key = e.key;
            let open = Button::new(SharedString::from(format!("start-example-{key}")))
                .label(tr("start-example-open"))
                .on_click(cx.listener(move |s, _, _, cx| s.open_example(key, cx)));
            Some(
                div()
                    .w(px(290.))
                    .flex_grow_1()
                    .flex()
                    .flex_col()
                    .justify_between()
                    .gap_2()
                    .p_3()
                    .rounded_lg()
                    .border_1()
                    .border_color(theme.border)
                    .bg(theme.sidebar)
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(div().text_base().child(said(card.title)))
                            .child(hint(
                                format!("{} · {}", card.industry, card.methodology).into(),
                            ))
                            .child(div().text_sm().child(said(card.about))),
                    )
                    .child(div().flex().child(open)),
            )
        });
        let industries = div()
            .flex()
            .flex_col()
            .gap_2()
            .child(heading(tr("start-industry-title")))
            .child(hint(tr("start-industry-about")))
            .child(div().flex().flex_wrap().gap_3().children(industry_cards));
        let local = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap_4()
            .child(heading(tr("start-local")))
            .child(folder_row)
            .child(license_row)
            .children(license_line.map(|t| hint(t.into())))
            .child(div().flex().child(open))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .pt_4()
                    .border_t_1()
                    .border_color(theme.border)
                    .child(heading(tr("start-new-title")))
                    .child(hint(tr("start-rules")))
                    .child(rules)
                    .child(div().flex().child(new)),
            )
            .children(error.map(|e| div().text_color(theme.danger).child(said(e))));
        let columns = div()
            .flex()
            .gap_8()
            .child(local)
            .children(self.server.clone().map(|server| {
                div()
                    .w(px(500.))
                    .pl_8()
                    .border_l_1()
                    .border_color(theme.border)
                    .child(server)
            }));
        div()
            .id("start-screen")
            .size_full()
            .overflow_y_scroll()
            .bg(theme.background)
            .text_color(theme.foreground)
            .child(
                div().flex().justify_center().py(px(48.)).child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_8()
                        .w(px(if self.server.is_some() { 1064. } else { 640. }))
                        .max_w_full()
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap_1()
                                .child(div().text_2xl().child("AegisTARA"))
                                .child(hint(tr("start-tagline"))),
                        )
                        .child(examples)
                        .child(industries)
                        .child(columns),
                ),
            )
    }
}
