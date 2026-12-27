//! The window's root: the start screen until a project is opened, then the
//! workbench, and the start screen again after Back to Start.

use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use aegis_client::app_settings::Category;
use aegis_client::folder::WorkspaceFolder;
use aegis_client::license_file::LocalLicense;
use aegis_client::phrase::{Explain as _, Phrase};
use aegis_client::settings::{Appearance, Settings};
use aegis_client::update_panel::UpdatePanel;
use aegis_model::{Methodology, Project};
use gpui::{
    AnyWindowHandle, App, AppContext as _, Bounds, Context, Entity, IntoElement,
    ParentElement as _, Render, Styled as _, Subscription, Task, TitlebarOptions, Window,
    WindowBounds, WindowHandle, WindowOptions, div, px, size,
};
use gpui_component::Root;

use super::app_settings::{AppSettingsEvent, AppSettingsView, SettingsSource};
use super::apply_appearance;
use super::commands::{CheckForUpdates, OpenAppSettings};
use super::server::{ServerEvent, ServerPane};
use super::start::{StartConfig, StartEvent, StartScreen};
use super::updates::Updates;
use super::workbench::{Workbench, WorkbenchEvent};

/// What the window shows.
pub enum Screen {
    /// The start screen.
    Start(Entity<StartScreen>),
    /// The workbench over a project.
    Workbench(Entity<Workbench>),
}

/// The window's root view.
pub struct Shell {
    config: StartConfig,
    main_window: AnyWindowHandle,
    font_size: gpui::Pixels,
    compact_density: bool,
    screen: Screen,
    server: Option<Entity<ServerPane>>,
    server_project: bool,
    _subscription: Subscription,
    _server_subscription: Option<Subscription>,
    _poll: Option<Task<()>>,
    app_settings: Option<(WindowHandle<Root>, Entity<AppSettingsView>)>,
    _settings_subscription: Option<Subscription>,
    _appearance_subscription: Subscription,
    updates: Entity<Updates>,
}

impl Shell {
    /// The shell on the start screen.
    pub fn new(config: StartConfig, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let settings = config
            .settings_path
            .as_deref()
            .map(Settings::load)
            .unwrap_or_default();
        Self::with_launch_settings(config, &settings, window, cx)
    }

    pub(super) fn with_launch_settings(
        config: StartConfig,
        settings: &Settings,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let font_size = px(f32::from(settings.font_size()));
        window.set_rem_size(font_size);
        apply_appearance(config.appearance, window, cx);
        let appearance_subscription = cx.observe_window_appearance(window, |this, window, cx| {
            if matches!(this.screen, Screen::Start(_))
                && this.config.appearance == Appearance::System
            {
                apply_appearance(Appearance::System, window, cx);
            }
        });
        let (server, server_subscription) = match &config.server {
            Some(setup) => {
                let pane = cx.new(|cx| ServerPane::new(&config, setup, window, cx));
                let sub =
                    cx.subscribe_in(&pane, window, |this, _, ev: &ServerEvent, window, cx| {
                        this.on_server(ev, window, cx);
                    });
                (Some(pane), Some(sub))
            }
            None => (None, None),
        };
        let (screen, subscription) = start(&config, server.clone(), window, cx);
        // The fallback when no workbench is focused; a focused workbench
        // handles the action itself and emits `OpenAppSettings`.
        let weak = cx.weak_entity();
        App::on_action(cx, move |_: &OpenAppSettings, cx| {
            let _ = weak.update(cx, |s, cx| s.open_app_settings(None, cx));
        });
        let weak = cx.weak_entity();
        App::on_action(cx, move |_: &CheckForUpdates, cx| {
            let _ = weak.update(cx, |s, cx| s.check_for_updates(cx));
        });
        let panel = UpdatePanel::for_this_user(config.settings_path.clone());
        let runtime = config.server.as_ref().map(|s| s.runtime.clone());
        let updates = cx.new(|_| Updates::new(panel, runtime));
        Self {
            config,
            main_window: window.window_handle(),
            font_size,
            compact_density: settings.compact_density(),
            screen,
            server,
            server_project: false,
            _subscription: subscription,
            _server_subscription: server_subscription,
            _poll: None,
            app_settings: None,
            _settings_subscription: None,
            _appearance_subscription: appearance_subscription,
            updates,
        }
    }

    /// The update check, shared with the App settings window.
    #[must_use]
    pub fn updates(&self) -> &Entity<Updates> {
        &self.updates
    }

    /// Opens App settings on Updates and checks for updates.
    pub fn check_for_updates(&mut self, cx: &mut Context<Self>) {
        self.open_app_settings(Some(Category::Updates), cx);
        self.updates.update(cx, |u, cx| u.check(cx));
    }

    /// The App settings view, once opened.
    #[must_use]
    pub fn app_settings(&self) -> Option<&Entity<AppSettingsView>> {
        self.app_settings.as_ref().map(|(_, v)| v)
    }

    /// The App settings window, once opened.
    #[must_use]
    pub fn app_settings_window(&self) -> Option<AnyWindowHandle> {
        self.app_settings.as_ref().map(|(h, _)| (*h).into())
    }

    /// Brings the App settings window to the front, opening it when closed.
    pub fn open_app_settings(&mut self, select: Option<Category>, cx: &mut Context<Self>) {
        if let Some((handle, view)) = &self.app_settings
            && handle
                .update(cx, |_, window, _| window.activate_window())
                .is_ok()
        {
            view.update(cx, |v, cx| v.reload_preferences(cx));
            return;
        }
        let source = self.settings_source(cx);
        let updates = self.updates.clone();
        let catalog = self.config.catalog.clone();
        let settings_path = self.config.settings_path.clone();
        let bounds = Bounds::centered(None, size(px(900.), px(640.)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(TitlebarOptions {
                title: Some(catalog.tr("app-settings-title").into()),
                ..Default::default()
            }),
            ..Default::default()
        };
        // `open_window` returns a task in gpui-pre 0.3.16, so the handle is
        // only known once it resolves; the view entity is handed back through
        // a cell because the build closure must be 'static.
        let font_size = self.font_size;
        let made: Rc<RefCell<Option<Entity<AppSettingsView>>>> = Rc::default();
        let made_in = made.clone();
        let opened = cx.open_window(options, move |window, cx| {
            window.set_rem_size(font_size);
            let view = cx.new(|cx| {
                AppSettingsView::new(catalog, source, updates, settings_path, window, cx)
            });
            *made_in.borrow_mut() = Some(view.clone());
            cx.new(|cx| Root::new(view, window, cx))
        });
        let this = cx.entity().downgrade();
        cx.spawn(async move |_this, cx| {
            let (handle, view) = match (opened.await, made.borrow().clone()) {
                (Ok(handle), Some(view)) => (handle, view),
                (Err(err), _) => {
                    eprintln!("could not open the App settings window: {err:#}");
                    return;
                }
                (Ok(_), None) => return,
            };
            let _ = this.update(cx, |this, cx| {
                if let Some(category) = select {
                    let source = this.settings_source(cx);
                    view.update(cx, |v, cx| {
                        v.set_source(source, cx);
                        if v.categories().contains(&category) {
                            v.select(category, cx);
                        }
                    });
                }
                this._settings_subscription =
                    Some(cx.subscribe(&view, |this, _, ev, cx| match ev {
                        AppSettingsEvent::AppearanceChanged(appearance) => {
                            this.config.appearance = *appearance;
                            let _ =
                                this.main_window
                                    .update(cx, |_, window, cx| match &this.screen {
                                        Screen::Start(_) => {
                                            apply_appearance(*appearance, window, cx)
                                        }
                                        Screen::Workbench(wb) => {
                                            wb.update(cx, |w, cx| {
                                                w.set_appearance(*appearance, window, cx)
                                            });
                                        }
                                    });
                        }
                        AppSettingsEvent::EditorChanged {
                            source_default,
                            autosave,
                            spell_check,
                        } => {
                            if let Screen::Workbench(wb) = &this.screen {
                                wb.update(cx, |w, cx| {
                                    w.set_editor_preferences(
                                        *source_default,
                                        *autosave,
                                        *spell_check,
                                        cx,
                                    )
                                });
                            }
                        }
                        AppSettingsEvent::DeveloperSourceChanged(enabled) => {
                            if let Screen::Workbench(wb) = &this.screen {
                                wb.update(cx, |w, cx| w.set_developer_source_view(*enabled, cx));
                            }
                        }
                        AppSettingsEvent::OpenProblems => {
                            if let Screen::Workbench(wb) = &this.screen {
                                let _ = this.main_window.update(cx, |_, window, cx| {
                                    window.activate_window();
                                    wb.update(cx, |w, cx| w.open_bottom_problems(window, cx));
                                });
                            }
                        }
                        AppSettingsEvent::SignOut => {
                            if let Some(pane) = &this.server {
                                pane.update(cx, |p, cx| p.sign_out(cx));
                            }
                        }
                    }));
                this.app_settings = Some((handle, view));
            });
        })
        .detach();
    }

    fn settings_source(&self, cx: &App) -> SettingsSource {
        let pane = self.server.as_ref().map(|p| p.read(cx));
        let license = match &self.screen {
            Screen::Workbench(w) => w.read(cx).license().cloned(),
            Screen::Start(s) => s.read(cx).license().cloned(),
        };
        SettingsSource {
            session: pane.and_then(|p| p.session().cloned()),
            signin: pane.map(ServerPane::view),
            server_project: self.server_project,
            workbench_open: self.workbench().is_some(),
            local_license: license,
        }
    }

    /// What the window shows.
    pub fn screen(&self) -> &Screen {
        &self.screen
    }

    /// The start screen, when shown.
    pub fn start_screen(&self) -> Option<&Entity<StartScreen>> {
        match &self.screen {
            Screen::Start(s) => Some(s),
            Screen::Workbench(_) => None,
        }
    }

    /// The workbench, when shown.
    pub fn workbench(&self) -> Option<&Entity<Workbench>> {
        match &self.screen {
            Screen::Workbench(w) => Some(w),
            Screen::Start(_) => None,
        }
    }

    /// The company-server pane, when configured.
    pub fn server_pane(&self) -> Option<&Entity<ServerPane>> {
        self.server.as_ref()
    }

    /// Drains finished update checks and pending updates on the server pane.
    pub fn pump(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.updates.update(cx, |u, cx| u.pump(cx));
        if let Some(pane) = &self.server {
            pane.update(cx, |p, cx| {
                p.pump(cx);
            });
        }
        if self.server_project
            && let Screen::Workbench(wb) = &self.screen
        {
            wb.update(cx, |w, cx| w.pump_hosted(window, cx));
        }
        self.update_settings_source(cx);
    }

    fn update_settings_source(&self, cx: &mut Context<Self>) {
        if let Some((_, view)) = &self.app_settings {
            let source = self.settings_source(cx);
            view.update(cx, |v, cx| v.set_source(source, cx));
        }
    }

    /// Starts a task that pumps the server pane every 50 ms for the life of
    /// the shell.
    pub fn start_polling(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.server.is_none() {
            return;
        }
        self._poll = Some(cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(50))
                    .await;
                if this
                    .update_in(cx, |shell, window, cx| shell.pump(window, cx))
                    .is_err()
                {
                    break;
                }
            }
        }));
    }

    /// Puts `folder` in the start screen's folder field and opens it under
    /// the license in the license field.
    pub fn open_path(&mut self, folder: &Path, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(s) = self.start_screen().cloned() {
            s.update(cx, |s, cx| {
                s.set_folder(folder, window, cx);
                s.open_local(cx);
            });
        }
    }

    fn on_server(&mut self, ev: &ServerEvent, window: &mut Window, cx: &mut Context<Self>) {
        // Never overwrite an active local folder or sample workbench with a
        // delayed remote download.
        if matches!(self.screen, Screen::Workbench(_)) && !self.server_project {
            return;
        }
        let ServerEvent::ShowProject {
            session,
            name,
            server,
        } = ev;
        let (wb, reuse) = match &self.screen {
            Screen::Workbench(w) if self.server_project => (w.clone(), true),
            _ => (self.workbench_view(window, cx), false),
        };
        wb.update(cx, |w, cx| {
            w.show_hosted(session.clone(), name, server.clone(), window, cx);
        });
        if !reuse {
            self.show_workbench(wb, true, window, cx);
        }
    }

    fn on_start(&mut self, ev: &StartEvent, window: &mut Window, cx: &mut Context<Self>) {
        let res = match ev {
            StartEvent::Open { folder, license } => self.open(folder, license, window, cx),
            StartEvent::Create {
                folder,
                license,
                rules,
            } => create(folder, rules)
                .map_err(|e| e.text_in(&self.config.catalog))
                .and_then(|()| self.open(folder, license, window, cx)),
            StartEvent::Sample | StartEvent::Demo => {
                let wb = self.workbench_view(window, cx);
                if matches!(ev, StartEvent::Demo) {
                    wb.update(cx, |w, cx| w.show_demo(window, cx));
                }
                self.show_workbench(wb, false, window, cx);
                Ok(())
            }
            StartEvent::Example(key) => {
                let wb = self.workbench_view(window, cx);
                wb.update(cx, |w, cx| w.show_example(key, window, cx))
                    .map(|()| self.show_workbench(wb, false, window, cx))
            }
        };
        if res.is_ok()
            && let Some(pane) = &self.server
        {
            pane.update(cx, |p, cx| p.close_project(cx));
        }
        if let Err(e) = res
            && let Some(s) = self.start_screen()
        {
            s.update(cx, |s, cx| s.set_error(Some(e), cx));
        }
    }

    /// Opens `folder` in a new workbench under `license` and remembers
    /// both paths; the start screen stays on an error.
    fn open(
        &mut self,
        folder: &Path,
        license: &LocalLicense,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let wb = self.workbench_view(window, cx);
        wb.update(cx, |w, cx| {
            w.set_license(Some(license.clone()));
            w.open_folder(folder, window, cx)
        })?;
        if let (Some(path), Some(s)) = (&self.config.settings_path, self.start_screen()) {
            // Reload first: other code may have written other fields.
            let mut settings = Settings::load(path);
            settings.standalone_folder = folder.display().to_string();
            settings.standalone_license = s.read(cx).license_file(cx).display().to_string();
            if let Err(err) = settings.save(path) {
                eprintln!("could not save the settings: {err}");
            }
        }
        self.show_workbench(wb, false, window, cx);
        Ok(())
    }

    fn workbench_view(&self, window: &mut Window, cx: &mut Context<Self>) -> Entity<Workbench> {
        let c = &self.config;
        let (catalog, appearance, path) =
            (c.catalog.clone(), c.appearance, c.settings_path.clone());
        cx.new(|cx| {
            let mut workbench = Workbench::new(catalog, appearance, path, window, cx);
            workbench.compact_density = self.compact_density;
            workbench
        })
    }

    fn show_workbench(
        &mut self,
        wb: Entity<Workbench>,
        server_project: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.server_project = server_project;
        self._subscription = cx.subscribe_in(&wb, window, |this, _, ev, window, cx| match ev {
            WorkbenchEvent::BackToStart => {
                if this.server_project
                    && let Some(pane) = &this.server
                {
                    pane.update(cx, |p, cx| p.close_project(cx));
                }
                this.server_project = false;
                let (screen, subscription) = start(&this.config, this.server.clone(), window, cx);
                this.screen = screen;
                this._subscription = subscription;
                this.update_settings_source(cx);
                window.set_window_title("AegisTARA");
                cx.notify();
            }
            WorkbenchEvent::OpenAppSettings => this.open_app_settings(None, cx),
            WorkbenchEvent::OpenProjectManagement => {
                this.open_app_settings(Some(Category::Project), cx);
            }
            WorkbenchEvent::CheckForUpdates => this.check_for_updates(cx),
            WorkbenchEvent::AppearanceChanged(appearance) => {
                this.config.appearance = *appearance;
                if let Some((_, view)) = &this.app_settings {
                    view.update(cx, |v, cx| {
                        v.preferences.appearance = appearance.code().to_owned();
                        cx.notify();
                    });
                }
            }
            WorkbenchEvent::DeveloperSourceChanged(enabled) => {
                if let Some((_, view)) = &this.app_settings {
                    view.update(cx, |v, cx| {
                        v.preferences.developer_source_view = *enabled;
                        cx.notify();
                    });
                }
            }
        });
        self.screen = Screen::Workbench(wb);
        self.update_settings_source(cx);
        cx.notify();
    }
}

/// A new start screen and the shell's subscription to it.
fn start(
    config: &StartConfig,
    server: Option<Entity<ServerPane>>,
    window: &mut Window,
    cx: &mut Context<Shell>,
) -> (Screen, Subscription) {
    let s = cx.new(|cx| StartScreen::new(config, server, window, cx));
    let sub = cx.subscribe_in(&s, window, |this, _, ev, window, cx| {
        this.on_start(ev, window, cx);
    });
    (Screen::Start(s), sub)
}

/// Creates an empty workspace in `folder` that uses the built-in methodology
/// `rules`, and releases its lock.
fn create(folder: &Path, rules: &str) -> Result<(), Phrase> {
    let methodology = Methodology::builtins()
        .find(|m| m.key() == rules)
        .ok_or(Phrase::Fixed("this app does not have the methodology"))?;
    let project = Project::new(Arc::new(methodology));
    drop(WorkspaceFolder::create(folder, &project).map_err(|e| e.phrase())?);
    Ok(())
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        super::widgets::begin_texts(window, cx);
        let body = div().size_full();
        match &self.screen {
            Screen::Start(s) => body.child(s.clone()),
            Screen::Workbench(w) => body.child(w.clone()),
        }
    }
}
