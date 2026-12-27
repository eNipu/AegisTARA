//! The Project access category of the App settings window (job 213, slice
//! 213d): the open server project's members and, for administrators, the
//! edit lock and the audit-chain check; renaming and, for administrators,
//! deleting the project (job 229).

use aegis_client::app_settings::{self, Confirm, ROLE_KEYS};
use aegis_client::commands::Command;
use aegis_client::state::{MembershipRow, Mode};
use gpui::{Context, Div, ParentElement as _, Styled as _, Window, div};
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::checkbox::Checkbox;
use gpui_component::input::Input;
use gpui_component::{ActiveTheme as _, Disableable as _, Sizable as _, StyledExt as _};

use super::app_settings::{AppSettingsView, col, muted, row, set_input};
use super::widgets::said;

/// The role a member gets when the stored choice is out of range: the least
/// capable one.
const FALLBACK_ROLE: &str = "viewer";

impl AppSettingsView {
    /// The open project's members, as last loaded.
    #[must_use]
    pub fn members(&self) -> Vec<MembershipRow> {
        self.view_model()
            .map(|vm| vm.memberships.clone())
            .unwrap_or_default()
    }

    /// The last membership change error, else why the list could not be read.
    #[must_use]
    pub fn members_error(&self) -> Option<String> {
        let vm = self.view_model()?;
        vm.membership_error
            .clone()
            .or_else(|| vm.memberships_error.clone())
    }

    /// Fills the add-member form; `role` indexes `ROLE_KEYS`.
    pub fn set_member_fields(
        &mut self,
        name: &str,
        group: bool,
        role: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        set_input(&self.member_name, name, window, cx);
        self.member_group = group;
        self.member_role = role;
        cx.notify();
    }

    /// Checks and sends the add-member form, then clears the name.
    pub fn add_member(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.member_name.read(cx).value().to_string();
        match app_settings::member_key(&name, self.member_group) {
            Err(e) => self.form_error = Some(self.catalog.tr(e.message_id())),
            Ok(member) => {
                let role = ROLE_KEYS.get(self.member_role).copied();
                let role = role.unwrap_or(FALLBACK_ROLE).to_owned();
                self.send(Command::SetMembership { member, role });
                set_input(&self.member_name, "", window, cx);
                self.form_error = None;
            }
        }
        cx.notify();
    }

    /// Gives `member` the role `role` at once.
    pub fn set_member_role(&mut self, member: &str, role: &str, cx: &mut Context<Self>) {
        let (member, role) = (member.to_owned(), role.to_owned());
        self.send(Command::SetMembership { member, role });
        cx.notify();
    }

    /// Removes `member` at once: a member can be added again.
    pub fn remove_member(&mut self, member: &str, cx: &mut Context<Self>) {
        let member = member.to_owned();
        self.send(Command::RemoveMembership { member });
        cx.notify();
    }

    /// Who holds the open project's edit lock, in words.
    #[must_use]
    pub fn lock_line(&self) -> String {
        let vm = self.view_model();
        let holder = vm
            .as_ref()
            .and_then(|vm| vm.project.as_ref()?.lock_holder.clone());
        match holder {
            Some(user) => self
                .catalog
                .tr_with("app-settings-lock-held", &[("user", &user)]),
            None => self.catalog.tr("app-settings-lock-free"),
        }
    }

    /// Asks before breaking the open project's edit lock.
    pub fn ask_break_lock(&mut self, cx: &mut Context<Self>) {
        let vm = self.view_model();
        let name = vm.and_then(|vm| Some(vm.project.as_ref()?.entry.name.clone()));
        if let Some(project) = name {
            self.ask(Confirm::BreakLock { project }, cx);
        }
    }

    /// Puts `text` in the new project name input.
    pub fn set_project_name_field(
        &mut self,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        set_input(&self.project_name, text, window, cx);
        cx.notify();
    }

    /// Whether the user holds the open project's edit lock, so may rename it.
    #[must_use]
    pub fn can_rename(&self) -> bool {
        self.view_model()
            .is_some_and(|vm| vm.project.as_ref().is_some_and(|p| p.mode == Mode::Editing))
    }

    /// Checks and sends the rename form, then clears it.
    pub fn rename_project(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.project_name.read(cx).value().to_string();
        match app_settings::rename_project(&text, self.can_rename()) {
            Err(e) => self.form_error = Some(self.catalog.tr(e.message_id())),
            Ok(command) => {
                self.send(command);
                set_input(&self.project_name, "", window, cx);
                self.form_error = None;
            }
        }
        cx.notify();
    }

    /// Asks before deleting the open project.
    pub fn ask_delete_project(&mut self, cx: &mut Context<Self>) {
        let vm = self.view_model();
        let entry = vm.and_then(|vm| Some(vm.project.as_ref()?.entry.clone()));
        if let Some(entry) = entry {
            let (id, project) = (entry.id, entry.name);
            self.ask(Confirm::DeleteProject { id, project }, cx);
        }
    }

    /// Checks the open project's audit chain.
    pub fn check_audit(&mut self, cx: &mut Context<Self>) {
        self.send(Command::VerifyAudit);
        cx.notify();
    }

    fn role_choice(
        &self,
        selected: Option<usize>,
        id: &'static str,
        ix: usize,
        on_pick: impl Fn(&mut Self, usize, &mut Context<Self>) + Clone + 'static,
        cx: &mut Context<Self>,
    ) -> Div {
        let buttons = ROLE_KEYS.iter().enumerate().map(|(k, key)| {
            let pick = on_pick.clone();
            let button = Button::new((id, ix * 6 + k))
                .small()
                .label(self.tr(&app_settings::role_label_id(key)))
                .on_click(cx.listener(move |s, _, _, cx| pick(s, k, cx)));
            if selected == Some(k) {
                button.primary()
            } else {
                button
            }
        });
        div().flex().flex_wrap().gap_1().children(buttons)
    }

    pub(super) fn render_project(&mut self, cx: &mut Context<Self>) -> Div {
        let members = self.members();
        let empty = members
            .is_empty()
            .then(|| muted(cx, self.tr("app-settings-no-members")));
        let rows: Vec<Div> = members
            .into_iter()
            .enumerate()
            .map(|(ix, m)| self.render_member(ix, m, cx))
            .collect();
        let group_box = Checkbox::new("app-settings-member-group")
            .label(self.tr("app-settings-member-group"))
            .checked(self.member_group)
            .on_click(cx.listener(|s, on: &bool, _, cx| {
                s.member_group = *on;
                cx.notify();
            }));
        let pick = |s: &mut Self, k: usize, cx: &mut Context<Self>| {
            s.member_role = k;
            cx.notify();
        };
        let roles = self.role_choice(
            Some(self.member_role),
            "app-settings-new-member-role",
            0,
            pick,
            cx,
        );
        let add = Button::new("app-settings-add-member")
            .primary()
            .label(self.tr("app-settings-add-member"))
            .on_click(cx.listener(|s, _, w, cx| s.add_member(w, cx)));
        let danger = cx.theme().danger;
        let error = self
            .members_error()
            .or_else(|| self.form_error.clone())
            .map(|e| div().text_color(danger).child(said(e)));
        let form = col()
            .child(Input::new(&self.member_name))
            .child(row(group_box))
            .child(roles)
            .child(row(add));
        let mut body = col()
            .child(
                col()
                    .child(
                        div()
                            .font_semibold()
                            .child(said(self.tr("app-settings-members"))),
                    )
                    .children(error)
                    .children(rows)
                    .children(empty)
                    .child(form),
            )
            .child(self.render_rename(cx));
        let admin = self
            .view_model()
            .is_some_and(|vm| vm.me.as_ref().is_some_and(|me| me.admin));
        if admin {
            body = body.child(self.render_project_admin(cx));
        }
        body
    }

    fn render_rename(&self, cx: &mut Context<Self>) -> Div {
        let can = self.can_rename();
        let rename = Button::new("app-settings-rename-project")
            .label(self.tr("app-settings-rename-project"))
            .disabled(!can)
            .on_click(cx.listener(|s, _, w, cx| s.rename_project(w, cx)));
        let needs_edit = (!can).then(|| muted(cx, self.tr("app-settings-rename-needs-edit")));
        let danger = cx.theme().danger;
        let error = self
            .form_error
            .clone()
            .map(|e| div().text_color(danger).child(said(e)));
        col()
            .child(
                div()
                    .font_semibold()
                    .child(said(self.tr("app-settings-project-name"))),
            )
            .child(Input::new(&self.project_name))
            .child(row(rename))
            .children(needs_edit)
            .children(error)
    }

    fn render_member(&self, ix: usize, m: MembershipRow, cx: &mut Context<Self>) -> Div {
        let current = ROLE_KEYS.iter().position(|k| *k == m.role);
        let member = m.member.clone();
        let pick = move |s: &mut Self, k: usize, cx: &mut Context<Self>| {
            if let Some(role) = ROLE_KEYS.get(k) {
                s.set_member_role(&member, role, cx);
            }
        };
        let roles = self.role_choice(current, "app-settings-member-role", ix, pick, cx);
        let member = m.member;
        let remove = Button::new(("app-settings-remove-member", ix))
            .small()
            .label(self.tr("app-settings-remove-member"))
            .on_click(cx.listener(move |s, _, _, cx| s.remove_member(&member, cx)));
        col()
            .gap_1()
            .p_2()
            .border_1()
            .border_color(cx.theme().border)
            .child(row(div().font_semibold().flex_1().child(said(m.name))).child(remove))
            .child(roles)
    }

    fn render_project_admin(&self, cx: &mut Context<Self>) -> Div {
        let break_lock = Button::new("app-settings-break-lock")
            .danger()
            .label(self.tr("app-settings-break-lock"))
            .on_click(cx.listener(|s, _, _, cx| s.ask_break_lock(cx)));
        let check = Button::new("app-settings-check-audit")
            .label(self.tr("app-settings-check-audit"))
            .on_click(cx.listener(|s, _, _, cx| s.check_audit(cx)));
        let lock = col()
            .child(
                div()
                    .font_semibold()
                    .child(said(self.tr("app-settings-edit-lock"))),
            )
            .child(muted(cx, self.lock_line()))
            .child(row(break_lock));
        let audit = col()
            .child(
                div()
                    .font_semibold()
                    .child(said(self.tr("app-settings-audit-check"))),
            )
            .child(row(check))
            .children(self.admin_text().map(|t| muted(cx, t)));
        let delete = Button::new("app-settings-delete-project")
            .danger()
            .label(self.tr("app-settings-delete-project"))
            .on_click(cx.listener(|s, _, _, cx| s.ask_delete_project(cx)));
        let delete = col()
            .child(
                div()
                    .font_semibold()
                    .child(said(self.tr("app-settings-delete-project"))),
            )
            .child(muted(cx, self.tr("app-settings-delete-project-note")))
            .child(row(delete));
        col().child(lock).child(audit).child(delete)
    }
}
