//! The rules of the App settings window (job 213): categories, search,
//! confirmations, form checks and the Accounts and License lines; the
//! Updates category (job 233). No UI toolkit.

use std::fmt;

use crate::audit::EventGroup;
use crate::commands::Command;
use crate::i18n::Catalog;
use crate::license_file::LocalLicense;
use crate::signin::{SignInView, Stage};
use crate::state::{ConnectionView, Me};
use crate::view::AdminAction;

/// One category of the App settings window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Category {
    /// Who is signed in, to which server.
    Accounts,
    /// The license.
    License,
    /// Update check and download; every user.
    Updates,
    /// Theme, density and text size.
    Appearance,
    /// The interface language.
    Language,
    /// Workbench keyboard shortcuts.
    Keymap,
    /// Markdown editing and saving preferences.
    Editor,
    /// When AI provider configuration will be available.
    AiProviders,
    /// Opt-in source views and developer diagnostics.
    Developer,
    /// Server administration (administrators only).
    Administration,
    /// The open server project's access.
    Project,
}

impl Category {
    /// The Fluent id of the category's name.
    #[must_use]
    pub const fn label_id(self) -> &'static str {
        match self {
            Self::Accounts => "app-settings-accounts",
            Self::License => "app-settings-license",
            Self::Updates => "app-settings-updates",
            Self::Appearance => "app-settings-appearance",
            Self::Language => "app-settings-language",
            Self::Keymap => "app-settings-keymap",
            Self::Editor => "app-settings-editor",
            Self::AiProviders => "app-settings-ai-providers",
            Self::Developer => "app-settings-developer",
            Self::Administration => "app-settings-administration",
            Self::Project => "app-settings-project",
        }
    }

    /// The Fluent ids of the rows the category holds, also its section
    /// headings.
    #[must_use]
    pub const fn items(self) -> &'static [&'static str] {
        match self {
            Self::Accounts => &[
                "app-settings-signed-in-as",
                "app-settings-server",
                "app-settings-change-password",
                "app-settings-sign-out",
            ],
            Self::License => &["app-settings-license-seats", "app-settings-license-expiry"],
            Self::Updates => &[
                "app-settings-update-address",
                "app-settings-check-updates",
                "app-settings-download-update",
            ],
            Self::Administration => &[
                "app-settings-password-login",
                "app-settings-users",
                "app-settings-sessions",
                "app-settings-event-log",
            ],
            Self::Appearance => &[
                "app-settings-theme",
                "app-settings-density",
                "app-settings-font-size",
            ],
            Self::Language => &["app-settings-ui-language"],
            Self::Keymap => &["app-settings-keymap-reset-all"],
            Self::Editor => &[
                "app-settings-editor-source",
                "app-settings-editor-autosave",
                "app-settings-editor-spell-check",
            ],
            Self::AiProviders => &["app-settings-ai-providers-availability"],
            Self::Developer => &[
                "app-settings-developer-source",
                "app-settings-developer-logs",
                "app-settings-developer-problems",
            ],
            Self::Project => &[
                "app-settings-members",
                "app-settings-edit-lock",
                "app-settings-audit-check",
                "app-settings-project-name",
                "app-settings-delete-project",
            ],
        }
    }
}

/// The categories a user sees, with Administration for administrators
/// and Project when a server project is open.
#[must_use]
pub fn categories(admin: bool, server_project: bool) -> Vec<Category> {
    let mut shown = vec![
        Category::Accounts,
        Category::License,
        Category::Updates,
        Category::Appearance,
        Category::Language,
        Category::Keymap,
        Category::Editor,
        Category::AiProviders,
        Category::Developer,
    ];
    if admin {
        shown.push(Category::Administration);
    }
    if server_project {
        shown.push(Category::Project);
    }
    shown
}

/// The categories of `shown`, in order, whose translated name or any
/// translated row name contains the trimmed query, ignoring case. An empty
/// query keeps them all.
#[must_use]
pub fn search(shown: &[Category], query: &str, catalog: &Catalog) -> Vec<Category> {
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return shown.to_vec();
    }
    let matches = |id: &str| catalog.tr(id).to_lowercase().contains(&query);
    shown
        .iter()
        .copied()
        .filter(|c| matches(c.label_id()) || c.items().iter().any(|id| matches(id)))
        .collect()
}

/// An action that cannot be undone, waiting for the user's confirmation
/// (engineering standards section 11, rule 1).
///
/// The derived form of `Debug` would show the password of `ResetPassword`;
/// it is written by hand to hide it, and a `Confirm` must still never be
/// logged.
#[derive(Clone, PartialEq, Eq)]
pub enum Confirm {
    /// Delete the user `username`.
    DeleteUser { username: String },
    /// Set the new `password` for the user `username`.
    ResetPassword { username: String, password: String },
    /// Disable the user `username`.
    DisableUser { username: String },
    /// End the open session `id` of the user `username`.
    RevokeSession { id: String, username: String },
    /// Break the edit lock of the open project, named `project`.
    BreakLock { project: String },
    /// Delete the project `id`, shown as `project`, with its history and
    /// baselines.
    DeleteProject { id: String, project: String },
    /// Turn password login off for the whole server.
    PasswordLoginOff,
}

impl fmt::Debug for Confirm {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DeleteUser { username: u } => write!(f, "DeleteUser {{ username: {u:?} }}"),
            Self::ResetPassword { username: u, .. } => {
                write!(f, "ResetPassword {{ username: {u:?}, password: \"…\" }}")
            }
            Self::DisableUser { username: u } => write!(f, "DisableUser {{ username: {u:?} }}"),
            Self::RevokeSession { id, username: u } => {
                write!(f, "RevokeSession {{ id: {id:?}, username: {u:?} }}")
            }
            Self::BreakLock { project } => write!(f, "BreakLock {{ project: {project:?} }}"),
            Self::DeleteProject { id, project } => {
                write!(f, "DeleteProject {{ id: {id:?}, project: {project:?} }}")
            }
            Self::PasswordLoginOff => f.write_str("PasswordLoginOff"),
        }
    }
}

impl Confirm {
    /// The question the confirmation asks, translated.
    #[must_use]
    pub fn title(&self, catalog: &Catalog) -> String {
        let (id, name, value) = match self {
            Self::DeleteUser { username: u } => ("app-settings-confirm-delete-user", "user", u),
            Self::ResetPassword { username: u, .. } => {
                ("app-settings-confirm-reset-password", "user", u)
            }
            Self::DisableUser { username: u } => ("app-settings-confirm-disable-user", "user", u),
            Self::RevokeSession { username: u, .. } => {
                ("app-settings-confirm-revoke-session", "user", u)
            }
            Self::BreakLock { project } => ("app-settings-confirm-break-lock", "project", project),
            Self::DeleteProject { project, .. } => {
                ("app-settings-confirm-delete-project", "project", project)
            }
            Self::PasswordLoginOff => return catalog.tr("app-settings-confirm-password-login-off"),
        };
        catalog.tr_with(id, &[(name, value)])
    }

    /// The Fluent id of the main button.
    #[must_use]
    pub const fn action_id(&self) -> &'static str {
        match self {
            Self::DeleteUser { .. } => "app-settings-delete-user",
            Self::ResetPassword { .. } => "app-settings-reset-password",
            Self::DisableUser { .. } => "app-settings-disable-user",
            Self::RevokeSession { .. } => "app-settings-revoke-session",
            Self::BreakLock { .. } => "app-settings-break-lock",
            Self::DeleteProject { .. } => "app-settings-delete-project",
            Self::PasswordLoginOff => "app-settings-password-login-off",
        }
    }

    /// The command the main button sends.
    #[must_use]
    pub fn command(&self) -> Command {
        Command::Admin(match self {
            Self::DeleteUser { username } => AdminAction::DeleteUser {
                username: username.clone(),
            },
            Self::ResetPassword { username, password } => AdminAction::ResetPassword {
                username: username.clone(),
                password: password.clone(),
            },
            Self::DisableUser { username } => AdminAction::SetDisabled {
                username: username.clone(),
                disabled: true,
            },
            Self::RevokeSession { id, username } => AdminAction::RevokeSession {
                id: id.clone(),
                username: username.clone(),
            },
            Self::BreakLock { .. } => return Command::BreakLock,
            Self::DeleteProject { id, .. } => return Command::DeleteProject(id.clone()),
            Self::PasswordLoginOff => AdminAction::SetPasswordLogin { enabled: false },
        })
    }
}

/// Why a form cannot be sent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FormError {
    /// The current password is empty.
    EmptyCurrent,
    /// The new password is empty.
    EmptyNew,
    /// The two new passwords differ.
    Mismatch,
    /// The user name is empty.
    EmptyUsername,
    /// The member is empty.
    EmptyMember,
    /// The new project name is empty.
    EmptyProjectName,
    /// The user does not hold the open project's edit lock.
    NotEditing,
}

impl FormError {
    /// The Fluent id of the message shown under the form.
    #[must_use]
    pub const fn message_id(self) -> &'static str {
        match self {
            Self::EmptyCurrent => "app-settings-error-current",
            Self::EmptyNew => "app-settings-error-new",
            Self::Mismatch => "app-settings-error-mismatch",
            Self::EmptyUsername => "app-settings-error-username",
            Self::EmptyMember => "app-settings-error-member",
            Self::EmptyProjectName => "app-settings-error-project-name",
            Self::NotEditing => "app-settings-error-not-editing",
        }
    }
}

/// The server's built-in roles (ACC-01), least to most capable.
pub const ROLE_KEYS: [&str; 6] = [
    "viewer",
    "reviewer",
    "analyst",
    "project_owner",
    "methodology_owner",
    "admin",
];

/// The Fluent id of a role's name.
#[must_use]
pub fn role_label_id(key: &str) -> String {
    format!("app-settings-role-{}", key.replace('_', "-"))
}

/// The wire member key for a typed user or group name.
///
/// # Errors
/// `EmptyMember` when the trimmed name is empty.
pub fn member_key(name: &str, group: bool) -> Result<String, FormError> {
    let name = name.trim();
    if name.is_empty() {
        return Err(FormError::EmptyMember);
    }
    let kind = if group { "group" } else { "user" };
    Ok(format!("{kind}:{name}"))
}

/// The Fluent id of an event-log filter chip; `None` is all events.
#[must_use]
pub const fn event_group_label_id(group: Option<EventGroup>) -> &'static str {
    match group {
        None => "app-settings-events-all",
        Some(EventGroup::Logins) => "app-settings-events-logins",
        Some(EventGroup::Exports) => "app-settings-events-exports",
        Some(EventGroup::AdminActions) => "app-settings-events-admin-actions",
        Some(EventGroup::Other) => "app-settings-events-other",
    }
}

/// Checks the change-password form. Passwords are taken as typed, never
/// trimmed.
///
/// # Errors
/// `EmptyCurrent`, `EmptyNew` or `Mismatch`, checked in that order.
pub fn change_password(current: &str, new: &str, repeat: &str) -> Result<Command, FormError> {
    if current.is_empty() {
        return Err(FormError::EmptyCurrent);
    }
    if new.is_empty() {
        return Err(FormError::EmptyNew);
    }
    if new != repeat {
        return Err(FormError::Mismatch);
    }
    Ok(Command::ChangePassword {
        current: current.to_owned(),
        new: new.to_owned(),
    })
}

/// Checks the rename-project form: `editing` is whether the user holds the
/// open project's edit lock. The name is trimmed.
///
/// # Errors
/// `EmptyProjectName` when the trimmed name is empty, else `NotEditing`
/// without the edit lock.
pub fn rename_project(name: &str, editing: bool) -> Result<Command, FormError> {
    let name = name.trim();
    if name.is_empty() {
        return Err(FormError::EmptyProjectName);
    }
    if !editing {
        return Err(FormError::NotEditing);
    }
    Ok(Command::RenameProject(name.to_owned()))
}

/// Checks the new-user form. The shown name falls back to the user name.
///
/// # Errors
/// `EmptyUsername` when the trimmed user name is empty, `EmptyNew` when the
/// password is empty.
pub fn create_user(
    username: &str,
    display_name: &str,
    password: &str,
    admin: bool,
) -> Result<Command, FormError> {
    let username = username.trim();
    if username.is_empty() {
        return Err(FormError::EmptyUsername);
    }
    if password.is_empty() {
        return Err(FormError::EmptyNew);
    }
    let display_name = Some(display_name.trim())
        .filter(|d| !d.is_empty())
        .unwrap_or(username);
    Ok(Command::Admin(AdminAction::CreateUser {
        username: username.to_owned(),
        display_name: display_name.to_owned(),
        password: password.to_owned(),
        admin,
    }))
}

/// The lines of the Accounts category: who is signed in, how, and where.
#[must_use]
pub fn account_lines(
    signin: Option<&SignInView>,
    me: Option<&Me>,
    catalog: &Catalog,
) -> Vec<String> {
    let Some(signin) = signin.filter(|s| s.stage == Stage::Online) else {
        let mut lines = vec![catalog.tr("app-settings-not-signed-in")];
        if let Some(s) = signin.filter(|s| !s.server_url.is_empty()) {
            lines.push(catalog.tr_with("app-settings-saved-server", &[("url", &s.server_url)]));
        }
        return lines;
    };
    let (display, subject) = match me {
        Some(me) => (me.display_name.as_str(), me.subject.as_str()),
        None => (signin.user.as_str(), signin.user.as_str()),
    };
    let mut lines = vec![catalog.tr_with(
        "app-settings-signed-in-line",
        &[("name", display), ("subject", subject)],
    )];
    if let Some(me) = me {
        let id = match me.method.as_str() {
            "password" => "app-settings-method-password",
            "oidc" => "app-settings-method-oidc",
            _ => "app-settings-method-development",
        };
        lines.push(catalog.tr_with("app-settings-method-line", &[("method", &catalog.tr(id))]));
    }
    let named = Some(&signin.server_name).filter(|n| !n.is_empty());
    let server = named.unwrap_or(&signin.server_url);
    lines.push(catalog.tr_with(
        "app-settings-server-line",
        &[("server", server), ("transport", &signin.transport)],
    ));
    lines
}

/// The lines of the License category: the server's license when signed in,
/// else the license file on this computer.
#[must_use]
pub fn license_lines(
    connection: Option<&ConnectionView>,
    local: Option<&LocalLicense>,
    catalog: &Catalog,
) -> Vec<String> {
    if let Some(ConnectionView::Online { license, .. }) = connection {
        return match license {
            Some(l) => l.lines(),
            None => vec![catalog.tr("app-settings-no-server-license")],
        };
    }
    let Some(l) = local else {
        return vec![catalog.tr("app-settings-no-license")];
    };
    let days = l.days_left.unwrap_or(0).to_string();
    let second = if !l.editing {
        catalog.tr("app-settings-local-expired")
    } else if l.grace {
        catalog.tr_with("app-settings-local-grace", &[("days", &days)])
    } else {
        catalog.tr_with("app-settings-local-valid", &[("days", &days)])
    };
    vec![
        catalog.tr_with("app-settings-local-licensed", &[("customer", &l.customer)]),
        second,
    ]
}
