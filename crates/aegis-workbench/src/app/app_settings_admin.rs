//! The Administration category of the App settings window (job 213, slice
//! 213c): the password-login switch and the server's users; slice 213d: the
//! open sessions and the event log. Passwords typed here are cleared from
//! their inputs as soon as they are sent or asked for.

use aegis_client::app_settings::{self, Category, Confirm, FormError};
use aegis_client::audit::{self, EventGroup, EventRow, SessionRow};
use aegis_client::commands::Command;
use aegis_client::state::{AiSettingsView, ServerSettingsView, UserRow};
use aegis_client::view::AdminAction;
use gpui::{Context, Div, ParentElement as _, SharedString, Styled as _, Window, div};
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::checkbox::Checkbox;
use gpui_component::input::Input;
use gpui_component::{ActiveTheme as _, Disableable as _, Sizable as _, StyledExt as _};

use super::app_settings::{AppSettingsView, col, field, muted, row, set_input};
use super::widgets::said;

impl AppSettingsView {
    /// The server's users, as last loaded.
    #[must_use]
    pub fn users(&self) -> Vec<UserRow> {
        self.view_model()
            .map(|vm| vm.users.clone())
            .unwrap_or_default()
    }

    /// The server's login switch, once loaded.
    #[must_use]
    pub fn server_settings(&self) -> Option<ServerSettingsView> {
        self.view_model().and_then(|vm| vm.settings)
    }

    /// The result of the last administration action.
    #[must_use]
    pub fn admin_text(&self) -> Option<String> {
        self.view_model().and_then(|vm| vm.admin_text.clone())
    }

    /// Checks and sends the new-user form; the password is always cleared.
    pub fn create_user_from_fields(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let [user, display, password] =
            [&self.new_user, &self.new_display, &self.new_user_password]
                .map(|i| i.read(cx).value().to_string());
        match app_settings::create_user(&user, &display, &password, self.new_user_admin) {
            Err(e) => self.form_error = Some(self.catalog.tr(e.message_id())),
            Ok(command) => {
                self.send(command);
                set_input(&self.new_user, "", window, cx);
                set_input(&self.new_display, "", window, cx);
                self.new_user_admin = false;
                self.form_error = None;
            }
        }
        set_input(&self.new_user_password, "", window, cx);
        cx.notify();
    }

    /// Fills the new-user form.
    pub fn set_new_user_fields(
        &mut self,
        username: &str,
        display_name: &str,
        password: &str,
        admin: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        set_input(&self.new_user, username, window, cx);
        set_input(&self.new_display, display_name, window, cx);
        set_input(&self.new_user_password, password, window, cx);
        self.new_user_admin = admin;
        cx.notify();
    }

    /// Grants or removes administrator rights at once.
    pub fn set_admin(&mut self, username: &str, admin: bool, cx: &mut Context<Self>) {
        let username = username.to_owned();
        self.send(Command::Admin(AdminAction::SetAdmin { username, admin }));
        cx.notify();
    }

    /// Enables a disabled user at once.
    pub fn enable_user(&mut self, username: &str, cx: &mut Context<Self>) {
        let username = username.to_owned();
        let disabled = false;
        self.send(Command::Admin(AdminAction::SetDisabled {
            username,
            disabled,
        }));
        cx.notify();
    }

    /// Asks before disabling `username`.
    pub fn ask_disable(&mut self, username: &str, cx: &mut Context<Self>) {
        let username = username.to_owned();
        self.ask(Confirm::DisableUser { username }, cx);
    }

    /// Asks before deleting `username`.
    pub fn ask_delete(&mut self, username: &str, cx: &mut Context<Self>) {
        let username = username.to_owned();
        self.ask(Confirm::DeleteUser { username }, cx);
    }

    /// Asks before setting the typed password for `username`, then clears
    /// the input.
    pub fn ask_reset_password(
        &mut self,
        username: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let password = self.reset_password.read(cx).value().to_string();
        if password.is_empty() {
            self.form_error = Some(self.catalog.tr(FormError::EmptyNew.message_id()));
            cx.notify();
            return;
        }
        self.form_error = None;
        let username = username.to_owned();
        self.ask(Confirm::ResetPassword { username, password }, cx);
        set_input(&self.reset_password, "", window, cx);
    }

    /// Fills the reset-password input.
    pub fn set_reset_password_field(
        &mut self,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        set_input(&self.reset_password, text, window, cx);
        cx.notify();
    }

    /// Turns password login on at once, or asks before turning it off.
    pub fn set_password_login(&mut self, on: bool, cx: &mut Context<Self>) {
        if on {
            let enabled = true;
            self.send(Command::Admin(AdminAction::SetPasswordLogin { enabled }));
            cx.notify();
        } else {
            self.ask(Confirm::PasswordLoginOff, cx);
        }
    }

    /// The server's AI suggestions, once loaded.
    #[must_use]
    pub fn ai_settings(&self) -> Option<AiSettingsView> {
        self.view_model().and_then(|vm| vm.ai.clone())
    }

    /// Switches the AI suggestions on or off at once.
    pub fn set_ai(&mut self, enabled: bool, cx: &mut Context<Self>) {
        self.send(Command::Admin(AdminAction::SetAi { enabled }));
        cx.notify();
    }

    /// The open sessions, as last loaded.
    #[must_use]
    pub fn sessions(&self) -> Vec<SessionRow> {
        self.view_model()
            .map(|vm| vm.sessions.clone())
            .unwrap_or_default()
    }

    /// Asks before ending the session `id`; an unknown id does nothing.
    pub fn ask_revoke(&mut self, id: &str, cx: &mut Context<Self>) {
        if let Some(row) = self.sessions().into_iter().find(|s| s.id == id) {
            let (id, username) = (row.id, row.user);
            self.ask(Confirm::RevokeSession { id, username }, cx);
        }
    }

    /// The event log rows of the chosen group.
    #[must_use]
    pub fn events(&self) -> Vec<EventRow> {
        self.view_model()
            .map(|vm| audit::filter(&vm.events, self.event_group))
            .unwrap_or_default()
    }

    /// Why the event log could not be read.
    #[must_use]
    pub fn events_error(&self) -> Option<String> {
        self.view_model().and_then(|vm| vm.events_error.clone())
    }

    /// Chooses the event log filter; `None` shows every event.
    pub fn set_event_group(&mut self, group: Option<EventGroup>, cx: &mut Context<Self>) {
        self.event_group = group;
        cx.notify();
    }

    /// Loads the users, sessions and event log again.
    pub fn refresh_admin(&mut self, cx: &mut Context<Self>) {
        self.on_enter(Category::Administration);
        cx.notify();
    }

    pub(super) fn render_admin(&mut self, cx: &mut Context<Self>) -> Div {
        let refresh = Button::new("app-settings-refresh")
            .label(self.tr("app-settings-refresh"))
            .on_click(cx.listener(|s, _, _, cx| s.refresh_admin(cx)));
        let login = self.render_password_login(cx);
        let ai = self.render_ai(cx);
        let danger = cx.theme().danger;
        let error = self.form_error.clone();
        let create = Button::new("app-settings-create-user")
            .primary()
            .label(self.tr("app-settings-create-user"))
            .on_click(cx.listener(|s, _, w, cx| s.create_user_from_fields(w, cx)));
        let admin_box = Checkbox::new("app-settings-administrator")
            .label(self.tr("app-settings-administrator"))
            .checked(self.new_user_admin)
            .on_click(cx.listener(|s, on: &bool, _, cx| {
                s.new_user_admin = *on;
                cx.notify();
            }));
        let fields = [
            ("app-settings-username", &self.new_user),
            ("app-settings-display-name", &self.new_display),
            ("app-settings-password", &self.new_user_password),
        ];
        let form = col()
            .children(fields.map(|(id, input)| field(self.tr(id), Input::new(input))))
            .child(row(admin_box).child(create));
        let reset = field(
            self.tr("app-settings-reset-password-field"),
            Input::new(&self.reset_password),
        );
        let rows: Vec<Div> = self
            .users()
            .iter()
            .enumerate()
            .map(|(ix, u)| self.render_user(ix, u, cx))
            .collect();
        let users = col()
            .child(
                div()
                    .font_semibold()
                    .child(said(self.tr("app-settings-users"))),
            )
            .children(self.admin_text().map(|t| muted(cx, t)))
            .children(error.map(|e| div().text_color(danger).child(said(e))))
            .child(form)
            .child(reset)
            .children(rows);
        let sessions = self.render_sessions(cx);
        let events = self.render_events(cx);
        let backup = col()
            .child(
                div()
                    .font_semibold()
                    .child(said(self.tr("app-settings-backup"))),
            )
            .child(muted(cx, self.tr("app-settings-backup-about")));
        col()
            .child(row(refresh))
            .child(login)
            .children(ai)
            .child(users)
            .child(sessions)
            .child(events)
            .child(backup)
    }

    fn render_sessions(&self, cx: &mut Context<Self>) -> Div {
        let sessions = self.sessions();
        let empty = sessions
            .is_empty()
            .then(|| muted(cx, self.tr("app-settings-no-sessions")));
        let rows: Vec<Div> = sessions
            .into_iter()
            .enumerate()
            .map(|(ix, s)| {
                let facts = self.catalog.tr_with(
                    "app-settings-session-facts",
                    &[
                        ("device", &s.device),
                        ("started", &s.started),
                        ("expires", &s.expires),
                    ],
                );
                let id = s.id.clone();
                let end = Button::new(("app-settings-revoke-session", ix))
                    .small()
                    .danger()
                    .label(self.tr("app-settings-revoke-session"))
                    .on_click(cx.listener(move |v, _, _, cx| v.ask_revoke(&id, cx)));
                row(div().font_semibold().child(said(s.user)))
                    .child(muted(cx, facts).flex_1())
                    .child(end)
            })
            .collect();
        col()
            .child(
                div()
                    .font_semibold()
                    .child(said(self.tr("app-settings-sessions"))),
            )
            .children(rows)
            .children(empty)
    }

    fn render_events(&self, cx: &mut Context<Self>) -> Div {
        let groups = [
            None,
            Some(EventGroup::Logins),
            Some(EventGroup::Exports),
            Some(EventGroup::AdminActions),
            Some(EventGroup::Other),
        ];
        let chips = groups.into_iter().enumerate().map(|(k, g)| {
            let chip = Button::new(("app-settings-events-chip", k))
                .small()
                .label(self.tr(app_settings::event_group_label_id(g)))
                .on_click(cx.listener(move |s, _, _, cx| s.set_event_group(g, cx)));
            if g == self.event_group {
                chip.primary()
            } else {
                chip
            }
        });
        let events = self.events();
        let note = match self.events_error() {
            Some(e) => Some(muted(cx, e)),
            None => events
                .is_empty()
                .then(|| muted(cx, self.tr("app-settings-no-events"))),
        };
        let rows = events.into_iter().map(|e| {
            row(muted(cx, e.when))
                .child(div().font_semibold().child(said(e.who)))
                .child(div().flex_1().child(said(e.what)))
                .child(muted(cx, e.about))
        });
        col()
            .child(
                div()
                    .font_semibold()
                    .child(said(self.tr("app-settings-event-log"))),
            )
            .child(div().flex().gap_2().children(chips))
            .children(rows)
            .children(note)
    }

    fn render_password_login(&self, cx: &mut Context<Self>) -> Div {
        let settings = self.server_settings();
        let on = settings.is_none_or(|s| s.password_login_enabled);
        let company = settings.is_some_and(|s| s.company_login_available);
        let state = if on {
            "app-settings-password-login-on"
        } else {
            "app-settings-password-login-off-state"
        };
        let company_id = if company {
            "app-settings-company-login-yes"
        } else {
            "app-settings-company-login-no"
        };
        let button_id = if on {
            "app-settings-password-login-off"
        } else {
            "app-settings-password-login-turn-on"
        };
        let switch = Button::new(button_id)
            .label(self.tr(button_id))
            .on_click(cx.listener(move |s, _, _, cx| s.set_password_login(!on, cx)));
        let switch = if on { switch.danger() } else { switch };
        col()
            .child(
                div()
                    .font_semibold()
                    .child(said(self.tr("app-settings-password-login"))),
            )
            .children(settings.map(|_| muted(cx, self.tr(state))))
            .children(settings.map(|_| muted(cx, self.tr(company_id))))
            .child(row(switch))
    }

    /// The switch and what the server's model can do; none before the server
    /// has answered, or on one without these settings.
    fn render_ai(&self, cx: &mut Context<Self>) -> Option<Div> {
        let ai = self.ai_settings()?;
        let state = if ai.models.is_empty() {
            self.tr("app-settings-ai-no-model").to_string()
        } else {
            let id = if ai.ready {
                "app-settings-ai-ready"
            } else {
                "app-settings-ai-not-checked"
            };
            self.catalog
                .tr_with(id, &[("model", &ai.models.join(", "))])
        };
        let on = ai.enabled;
        let switch = Checkbox::new("app-settings-ai-switch")
            .label(self.tr("app-settings-ai-switch"))
            .checked(on)
            // Switching off always works.
            .disabled(!on && !ai.ready)
            .on_click(cx.listener(|s, on: &bool, _, cx| s.set_ai(*on, cx)));
        Some(
            col()
                .child(
                    div()
                        .font_semibold()
                        .child(said(self.tr("app-settings-ai"))),
                )
                .child(muted(cx, self.tr("app-settings-ai-about")))
                .child(muted(cx, state))
                .child(row(switch)),
        )
    }

    fn render_user(&self, ix: usize, user: &UserRow, cx: &mut Context<Self>) -> Div {
        let sessions = user.sessions.to_string();
        let facts = self.catalog.tr_with(
            "app-settings-user-facts",
            &[("last", &user.last_login), ("sessions", &sessions)],
        );
        let pill = |id: &str| {
            div()
                .px_2()
                .rounded_md()
                .border_1()
                .border_color(cx.theme().border)
                .text_xs()
                .child(said(self.tr(id)))
        };
        let pills = [
            user.admin.then(|| pill("app-settings-administrator")),
            user.disabled.then(|| pill("app-settings-disabled")),
        ];
        let name = user.username.clone();
        let small = |action: &'static str, label: &str| {
            Button::new((action, ix)).small().label(self.tr(label))
        };
        let (n, admin) = (name.clone(), user.admin);
        let admin_btn = small(
            "app-settings-user-admin",
            if admin {
                "app-settings-remove-admin"
            } else {
                "app-settings-grant-admin"
            },
        )
        .on_click(cx.listener(move |s, _, _, cx| s.set_admin(&n, !admin, cx)));
        let (n, disabled) = (name.clone(), user.disabled);
        let disable_btn = small(
            "app-settings-user-disable",
            if disabled {
                "app-settings-enable-user"
            } else {
                "app-settings-disable-user"
            },
        )
        .on_click(cx.listener(move |s, _, _, cx| {
            if disabled {
                s.enable_user(&n, cx);
            } else {
                s.ask_disable(&n, cx);
            }
        }));
        let n = name.clone();
        let reset_btn = small(
            "app-settings-user-reset-password",
            "app-settings-reset-password",
        )
        .on_click(cx.listener(move |s, _, w, cx| s.ask_reset_password(&n, w, cx)));
        let delete_btn = small("app-settings-user-delete", "app-settings-delete-user")
            .danger()
            .on_click(cx.listener(move |s, _, _, cx| s.ask_delete(&name, cx)));
        let display: SharedString = user.display_name.clone().into();
        let head = row(div().font_semibold().child(said(user.username.clone())))
            .child(said(display))
            .children(pills.into_iter().flatten());
        col()
            .gap_1()
            .p_2()
            .border_1()
            .border_color(cx.theme().border)
            .child(head)
            .child(muted(cx, facts))
            .child(
                row(admin_btn)
                    .child(disable_btn)
                    .child(reset_btn)
                    .child(delete_btn),
            )
    }
}
