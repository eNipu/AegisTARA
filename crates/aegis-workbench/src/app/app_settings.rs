//! The App settings window (job 213): a search box and category list on the
//! left, the chosen category on the right. All rules (categories, search,
//! confirmations, form checks, lines) live in `aegis_client::app_settings`;
//! this view only draws them and sends session commands. The Updates
//! category (job 233) is in `app_settings_updates`.

use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use aegis_client::app_settings::{self, Category, Confirm};
use aegis_client::audit::EventGroup;
use aegis_client::commands::Command;
use aegis_client::i18n::Catalog;
use aegis_client::license_file::LocalLicense;
use aegis_client::session::Session;
use aegis_client::settings::{Appearance, Settings};
use aegis_client::signin::{SignInView, Stage};
use aegis_client::state::{Me, ViewModel};
use gpui::{
    App, AppContext as _, Context, Div, Entity, EventEmitter, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, SharedString, StatefulInteractiveElement as _, Styled as _,
    Subscription, Window, div, px,
};
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::input::{Input, InputEvent, InputState};
use gpui_component::{ActiveTheme as _, Disableable as _};

use super::updates::Updates;
use super::widgets::said;

/// What the App settings window reads from the main window.
#[derive(Clone, Default)]
pub struct SettingsSource {
    /// The company-server session, once one is started.
    pub session: Option<Session>,
    /// What the sign-in screen shows now.
    pub signin: Option<SignInView>,
    /// Whether a server project is open in the workbench.
    pub server_project: bool,
    /// Whether a local or hosted project is open in the workbench.
    pub workbench_open: bool,
    /// The license file checked on this computer, if any.
    pub local_license: Option<LocalLicense>,
}

/// What the App settings window asks the main window to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AppSettingsEvent {
    /// Sign out of the company server.
    SignOut,
    /// Apply the saved theme in the main window.
    AppearanceChanged(Appearance),
    /// Apply the saved developer source view preference.
    DeveloperSourceChanged(bool),
    /// Show Problems in the main window.
    OpenProblems,
    /// Apply the saved Markdown preferences in the workbench.
    EditorChanged {
        /// Start a new Markdown draft in source mode.
        source_default: Option<bool>,
        /// Save after applying Markdown changes.
        autosave: Option<bool>,
        /// Offer a local English spelling check.
        spell_check: Option<bool>,
    },
}

/// The App settings window's view.
pub struct AppSettingsView {
    pub(super) catalog: Rc<Catalog>,
    pub(super) source: SettingsSource,
    pub(super) category: Category,
    pub(super) search: Entity<InputState>,
    pub(super) current: Entity<InputState>,
    pub(super) new_password: Entity<InputState>,
    pub(super) repeat: Entity<InputState>,
    pub(super) form_error: Option<String>,
    pub(super) pending: Option<Confirm>,
    pub(super) new_user: Entity<InputState>,
    pub(super) new_display: Entity<InputState>,
    pub(super) new_user_password: Entity<InputState>,
    pub(super) reset_password: Entity<InputState>,
    pub(super) new_user_admin: bool,
    pub(super) event_group: Option<EventGroup>,
    pub(super) member_name: Entity<InputState>,
    pub(super) member_group: bool,
    pub(super) member_role: usize,
    pub(super) project_name: Entity<InputState>,
    pub(super) updates: Entity<Updates>,
    pub(super) update_address: Entity<InputState>,
    pub(super) update_error: Option<String>,
    pub(super) settings_path: Option<PathBuf>,
    pub(super) preferences: Settings,
    pub(super) preference_error: Option<SharedString>,
    pub(super) keymap_input: Entity<InputState>,
    pub(super) keymap_selection: Option<&'static str>,
    pub(super) keymap_error: Option<SharedString>,
    seen: Option<u64>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<AppSettingsEvent> for AppSettingsView {}

impl AppSettingsView {
    /// The view on the Accounts category.
    pub fn new(
        catalog: Rc<Catalog>,
        source: SettingsSource,
        updates: Entity<Updates>,
        settings_path: Option<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut input = |id: &str, masked: bool, cx: &mut Context<Self>| {
            let ph = catalog.tr(id);
            cx.new(|cx| InputState::new(window, cx).placeholder(ph).masked(masked))
        };
        let search = input("app-settings-search", false, cx);
        let current = input("app-settings-current-password", true, cx);
        let new_password = input("app-settings-new-password", true, cx);
        let repeat = input("app-settings-repeat-password", true, cx);
        let new_user = input("app-settings-username", false, cx);
        let new_display = input("app-settings-display-name", false, cx);
        let new_user_password = input("app-settings-password", true, cx);
        let reset_password = input("app-settings-reset-password-field", true, cx);
        let member_name = input("app-settings-member-name", false, cx);
        let project_name = input("app-settings-project-name-field", false, cx);
        let update_address = input("app-settings-update-address-placeholder", false, cx);
        let keymap_input = input("app-settings-keymap-chord", false, cx);
        let address = updates.read(cx).panel().address().to_owned();
        update_address.update(cx, |i, cx| i.set_value(address, window, cx));
        let sub = cx.subscribe(&search, |_, _, _: &InputEvent, cx| cx.notify());
        let observe = cx.observe(&updates, |_, _, cx| cx.notify());
        let activation = cx.observe_window_activation(window, |this, window, cx| {
            if window.is_window_active() {
                this.reload_preferences(cx);
            }
        });
        let preferences = settings_path
            .as_deref()
            .map(Settings::load)
            .unwrap_or_default();
        Self {
            catalog,
            source,
            category: Category::Accounts,
            search,
            current,
            new_password,
            repeat,
            form_error: None,
            pending: None,
            new_user,
            new_display,
            new_user_password,
            reset_password,
            new_user_admin: false,
            event_group: None,
            member_name,
            member_group: false,
            member_role: 1,
            project_name,
            updates,
            update_address,
            update_error: None,
            settings_path,
            preferences,
            preference_error: None,
            keymap_input,
            keymap_selection: None,
            keymap_error: None,
            seen: None,
            _subscriptions: vec![sub, observe, activation],
        }
    }

    /// Takes what the main window shows now; redraws only on a change.
    pub fn set_source(&mut self, source: SettingsSource, cx: &mut Context<Self>) {
        let seen = source.session.as_ref().map(|s| s.view().revision);
        let changed = seen != self.seen
            || source.signin != self.source.signin
            || source.server_project != self.source.server_project
            || source.workbench_open != self.source.workbench_open
            || source.local_license != self.source.local_license;
        self.source = source;
        self.seen = seen;
        if !self.categories().contains(&self.category) {
            self.category = Category::Accounts;
            self.pending = None;
        }
        if changed {
            cx.notify();
        }
    }

    /// The session's view model, when a session runs.
    #[must_use]
    pub fn view_model(&self) -> Option<Arc<ViewModel>> {
        self.source.session.as_ref().map(Session::view)
    }

    /// The categories this user sees.
    #[must_use]
    pub fn categories(&self) -> Vec<Category> {
        let admin = self.me().is_some_and(|me| me.admin);
        app_settings::categories(admin, self.source.server_project)
    }

    /// The categories matching the search box.
    #[must_use]
    pub fn shown(&self, cx: &App) -> Vec<Category> {
        let query = self.search.read(cx).value().to_string();
        app_settings::search(&self.categories(), &query, &self.catalog)
    }

    /// The chosen category.
    #[must_use]
    pub fn category(&self) -> Category {
        self.category
    }

    /// Chooses `category`.
    pub fn select(&mut self, category: Category, cx: &mut Context<Self>) {
        self.category = category;
        self.pending = None;
        self.form_error = None;
        self.on_enter(category);
        cx.notify();
    }

    /// Loads what `category` shows when it is entered.
    pub(super) fn on_enter(&self, category: Category) {
        match category {
            Category::Administration => {
                for c in [
                    Command::LoadUsers,
                    Command::LoadSessions,
                    Command::LoadEvents,
                ] {
                    self.send(c);
                }
            }
            Category::Project => self.send(Command::LoadMemberships),
            Category::Accounts
            | Category::License
            | Category::Updates
            | Category::Appearance
            | Category::Language
            | Category::Keymap
            | Category::Editor
            | Category::Developer => {}
        }
    }

    /// Puts `text` in the search box.
    pub fn set_query(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        set_input(&self.search, text, window, cx);
        cx.notify();
    }

    /// The lines of the Accounts category.
    #[must_use]
    pub fn account_lines(&self) -> Vec<String> {
        let me = self.me();
        app_settings::account_lines(self.source.signin.as_ref(), me.as_ref(), &self.catalog)
    }

    /// The lines of the License category.
    #[must_use]
    pub fn license_lines(&self) -> Vec<String> {
        let vm = self.view_model();
        let connection = vm.as_ref().map(|vm| &vm.connection);
        let local = self.source.local_license.as_ref();
        app_settings::license_lines(connection, local, &self.catalog)
    }

    /// Whether Sign out may be pressed: signed in, no server project open.
    #[must_use]
    pub fn can_sign_out(&self) -> bool {
        self.signed_in() && !self.source.server_project
    }

    /// Asks the main window to sign out, when allowed.
    pub fn sign_out(&mut self, cx: &mut Context<Self>) {
        if self.can_sign_out() {
            cx.emit(AppSettingsEvent::SignOut);
        }
    }

    /// Checks and sends the change-password form, then clears it.
    pub fn change_password(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let [current, new, repeat] = [&self.current, &self.new_password, &self.repeat]
            .map(|i| i.read(cx).value().to_string());
        match app_settings::change_password(&current, &new, &repeat) {
            Err(e) => self.form_error = Some(self.catalog.tr(e.message_id())),
            Ok(command) => {
                self.send(command);
                self.form_error = None;
            }
        }
        self.set_password_fields("", "", "", window, cx);
    }

    /// Fills the three password inputs.
    pub fn set_password_fields(
        &mut self,
        current: &str,
        new: &str,
        repeat: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        set_input(&self.current, current, window, cx);
        set_input(&self.new_password, new, window, cx);
        set_input(&self.repeat, repeat, window, cx);
        cx.notify();
    }

    /// The message under the change-password form.
    #[must_use]
    pub fn form_error(&self) -> Option<&str> {
        self.form_error.as_deref()
    }

    /// The newest notice of the session.
    #[must_use]
    pub fn last_notice(&self) -> Option<String> {
        Some(self.view_model()?.notices.last()?.text.clone())
    }

    /// Asks for confirmation before `confirm` is sent.
    pub fn ask(&mut self, confirm: Confirm, cx: &mut Context<Self>) {
        self.pending = Some(confirm);
        cx.notify();
    }

    /// The action waiting for confirmation.
    #[must_use]
    pub fn pending(&self) -> Option<&Confirm> {
        self.pending.as_ref()
    }

    /// Sends the waiting action.
    pub fn confirm(&mut self, cx: &mut Context<Self>) {
        if let Some(c) = self.pending.take() {
            self.send(c.command());
        }
        cx.notify();
    }

    /// Drops the waiting action.
    pub fn cancel(&mut self, cx: &mut Context<Self>) {
        self.pending = None;
        cx.notify();
    }

    /// Sends `command` to the session; nothing without one.
    pub(super) fn send(&self, command: Command) {
        if let Some(session) = &self.source.session {
            let _ = session.send(command);
        }
    }

    fn me(&self) -> Option<Me> {
        self.view_model().and_then(|vm| vm.me.clone())
    }

    fn signed_in(&self) -> bool {
        let stage = self.source.signin.as_ref().map(|s| s.stage);
        stage == Some(Stage::Online)
    }

    pub(super) fn tr(&self, id: &str) -> SharedString {
        self.catalog.tr(id).into()
    }

    pub(super) fn btn(
        &self,
        id: &'static str,
        cx: &mut Context<Self>,
        on: fn(&mut Self, &mut Window, &mut Context<Self>),
    ) -> Button {
        Button::new(id)
            .label(self.tr(id))
            .on_click(cx.listener(move |s, _, w, cx| on(s, w, cx)))
    }

    fn render_accounts(&self, cx: &mut Context<Self>) -> Div {
        let password = self.me().is_some_and(|me| me.method == "password");
        let form = password.then(|| {
            let danger = cx.theme().danger;
            let error = self.form_error.clone();
            let change = self.btn("app-settings-change-password", cx, Self::change_password);
            let fields = [
                ("app-settings-current-password", &self.current),
                ("app-settings-new-password", &self.new_password),
                ("app-settings-repeat-password", &self.repeat),
            ];
            col()
                .children(fields.map(|(id, input)| field(self.tr(id), Input::new(input))))
                .child(row(change))
                .children(error.map(|e| div().text_color(danger).child(said(e))))
                .children(self.last_notice().map(|n| muted(cx, n)))
        });
        let close_first = (self.signed_in() && self.source.server_project)
            .then(|| muted(cx, self.tr("app-settings-sign-out-close-project")));
        let sign_out = self
            .btn("app-settings-sign-out", cx, |s, _, cx| s.sign_out(cx))
            .disabled(!self.can_sign_out());
        col()
            .children(self.account_lines().into_iter().map(|l| muted(cx, l)))
            .children(form)
            .child(row(sign_out))
            .children(close_first)
    }

    fn render_pending(&self, confirm: &Confirm, cx: &mut Context<Self>) -> Div {
        let strip = row(div().flex_1().child(said(confirm.title(&self.catalog))))
            .p_2()
            .border_1()
            .border_color(cx.theme().danger);
        let ok = Button::new("app-settings-confirm")
            .danger()
            .label(self.tr(confirm.action_id()))
            .on_click(cx.listener(|s, _, _, cx| s.confirm(cx)));
        let cancel = self.btn("app-settings-cancel", cx, |s, _, cx| s.cancel(cx));
        strip.child(ok).child(cancel)
    }
}

impl Render for AppSettingsView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let shown = self.shown(cx);
        let nothing = shown
            .is_empty()
            .then(|| muted(cx, self.tr("app-settings-nothing-found")));
        let buttons = shown.iter().enumerate().map(|(ix, &c)| {
            let btn = Button::new(("app-settings-category", ix))
                .label(self.tr(c.label_id()))
                .on_click(cx.listener(move |s, _, _, cx| s.select(c, cx)));
            if c == self.category {
                btn.primary()
            } else {
                btn.ghost()
            }
        });
        let left = col()
            .w(px(220.))
            .flex_none()
            .p_3()
            .border_r_1()
            .border_color(cx.theme().border)
            .child(Input::new(&self.search))
            .children(buttons)
            .children(nothing);
        let pending = self.pending.clone().map(|c| self.render_pending(&c, cx));
        let body = match self.category {
            Category::Accounts => self.render_accounts(cx),
            Category::License => col().children(self.license_lines()),
            Category::Updates => self.render_updates(cx),
            Category::Appearance => self.render_appearance(cx),
            Category::Language => self.render_language(cx),
            Category::Keymap => self.render_keymap(cx),
            Category::Editor => self.render_editor(cx),
            Category::Developer => self.render_developer(cx),
            Category::Administration => self.render_admin(cx),
            Category::Project => self.render_project(cx),
        };
        let right = col()
            .id("app-settings-body")
            .flex_1()
            .min_w_0()
            .overflow_y_scroll()
            .p_4()
            .child(
                div()
                    .text_lg()
                    .child(said(self.tr(self.category.label_id()))),
            )
            .children(pending)
            .child(body);
        div()
            .size_full()
            .flex()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .child(left)
            .child(right)
    }
}

pub(super) fn col() -> Div {
    div().flex().flex_col().gap_3()
}

pub(super) fn row(el: impl IntoElement) -> Div {
    div().flex().gap_2().child(el)
}

pub(super) fn muted(cx: &App, text: impl Into<SharedString>) -> Div {
    div()
        .text_sm()
        .text_color(cx.theme().muted_foreground)
        .child(said(text.into()))
}

pub(super) fn field(label: SharedString, input: impl IntoElement) -> Div {
    div()
        .flex()
        .flex_col()
        .gap_1()
        .child(said(label))
        .child(input)
}

pub(super) fn set_input(input: &Entity<InputState>, text: &str, window: &mut Window, cx: &mut App) {
    let text = text.to_owned();
    input.update(cx, |i, cx| i.set_value(text, window, cx));
}
