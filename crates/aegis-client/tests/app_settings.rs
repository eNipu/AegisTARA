//! The rules of the App settings window (job 213, slice 213a).

use aegis_client::app_settings::{
    Category, Confirm, FormError, ROLE_KEYS, account_lines, categories, change_password,
    create_user, event_group_label_id, license_lines, member_key, rename_project, role_label_id,
    search,
};
use aegis_client::audit::EventGroup;
use aegis_client::commands::Command;
use aegis_client::i18n::{Catalog, Language};
use aegis_client::license_file::LocalLicense;
use aegis_client::signin::{SignInView, Stage};
use aegis_client::state::{ConnectionView, LicenseView, Me};
use aegis_client::view::AdminAction;
use aegis_proto::LicenseInfo;
use aegis_proto::license_info::State;

use Category::{
    Accounts, Administration, Appearance, Developer, Editor, Keymap, Language as LanguageCategory,
    License, Project, Updates,
};

fn en() -> Catalog {
    Catalog::load(Language::En)
}

#[test]
fn categories_follow_admin_and_server_project() {
    assert_eq!(
        categories(false, false),
        vec![
            Accounts,
            License,
            Updates,
            Appearance,
            LanguageCategory,
            Keymap,
            Editor,
            Developer,
        ]
    );
    assert_eq!(
        categories(true, false),
        vec![
            Accounts,
            License,
            Updates,
            Appearance,
            LanguageCategory,
            Keymap,
            Editor,
            Developer,
            Administration
        ]
    );
    assert_eq!(
        categories(false, true),
        vec![
            Accounts,
            License,
            Updates,
            Appearance,
            LanguageCategory,
            Keymap,
            Editor,
            Developer,
            Project
        ]
    );
    assert_eq!(
        categories(true, true),
        vec![
            Accounts,
            License,
            Updates,
            Appearance,
            LanguageCategory,
            Keymap,
            Editor,
            Developer,
            Administration,
            Project
        ]
    );
}

#[test]
fn search_matches_labels_and_items_ignoring_case() {
    let c = en();
    let all = categories(true, true);
    assert_eq!(search(&all, "", &c), all);
    assert_eq!(search(&all, "  ", &c), all);
    assert_eq!(search(&all, "password", &c), vec![Accounts, Administration]);
    assert_eq!(search(&all, "SEAT", &c), vec![License]);
    assert_eq!(search(&all, "lock", &c), vec![Project]);
    assert_eq!(search(&all, "admin", &c), vec![Administration]);
    assert_eq!(search(&all, "download", &c), vec![Updates]);
    assert_eq!(search(&all, "markdown source mode", &c), vec![Editor]);
    assert_eq!(search(&all, "applying Markdown", &c), vec![Editor]);
    assert_eq!(search(&all, "english spelling", &c), vec![Editor]);
    assert_eq!(search(&all, "zzz", &c), Vec::<Category>::new());
    assert_eq!(search(&all, "rename", &c), Vec::<Category>::new());
    assert_eq!(search(&all, "project name", &c), vec![Project]);
    let few = categories(false, false);
    assert_eq!(search(&few, "password", &c), vec![Accounts]);
    assert_eq!(search(&few, "lock", &c), Vec::<Category>::new());
}

#[test]
fn preference_search_uses_localized_row_labels() {
    let shown = categories(true, true);
    let ja = Catalog::load(Language::Ja);
    assert_eq!(search(&shown, "文字サイズ", &ja), vec![Appearance]);
    assert_eq!(
        search(&shown, "インターフェースの言語", &ja),
        vec![LanguageCategory]
    );
    assert_eq!(search(&shown, " TABLE DENSITY ", &en()), vec![Appearance]);
}

#[test]
fn developer_rows_are_searchable_in_each_locale() {
    let shown = categories(false, false);
    for (language, source) in [
        (Language::En, "read-only JSON"),
        (Language::Ja, "読み取り専用の JSON"),
        (Language::Pseudo, "réâd-ônly JSON"),
    ] {
        let catalog = Catalog::load(language);
        assert_eq!(search(&shown, source, &catalog), vec![Developer]);
        let label = catalog.tr(Developer.label_id());
        assert!(!label.starts_with('['));
        assert_eq!(search(&shown, &label, &catalog), vec![Developer]);
    }
}

/// Release 1.0 ships no AI provider settings (job 243): no category, and no
/// search finds one.
#[test]
fn no_ai_provider_category_in_1_0() {
    let shown = categories(true, true);
    for (language, query) in [
        (Language::En, "AI provider"),
        (Language::En, "Phase 7"),
        (Language::Ja, "AI プロバイダー"),
    ] {
        assert_eq!(
            search(&shown, query, &Catalog::load(language)),
            Vec::<Category>::new()
        );
    }
}

#[test]
fn spelling_check_search_and_status_are_localized() {
    let shown = categories(true, true);
    for (language, query) in [
        (Language::En, "spelling check"),
        (Language::Ja, "スペルチェック"),
        (Language::Pseudo, "spéllîng chéck"),
    ] {
        let catalog = Catalog::load(language);
        assert_eq!(search(&shown, query, &catalog), vec![Editor]);
        for id in [
            "app-settings-editor-spell-check-help",
            "md-check-spelling",
            "md-spelling-checking",
            "md-spelling-clear",
            "md-spelling-unavailable",
        ] {
            assert!(!catalog.tr(id).starts_with('['), "{id} in {language:?}");
        }
        let findings = catalog.tr_with("md-spelling-findings", &[("words", "typo")]);
        assert!(findings.contains("typo"), "{findings} in {language:?}");
    }
}

#[test]
fn every_confirmation_has_title_button_and_command() {
    let c = en();
    let cases = [
        (
            Confirm::DeleteUser {
                username: "bob".into(),
            },
            "Delete user 'bob'?",
            "app-settings-delete-user",
            Command::Admin(AdminAction::DeleteUser {
                username: "bob".into(),
            }),
        ),
        (
            Confirm::ResetPassword {
                username: "bob".into(),
                password: "pw".into(),
            },
            "Set a new password for 'bob'?",
            "app-settings-reset-password",
            Command::Admin(AdminAction::ResetPassword {
                username: "bob".into(),
                password: "pw".into(),
            }),
        ),
        (
            Confirm::DisableUser {
                username: "bob".into(),
            },
            "Disable user 'bob'?",
            "app-settings-disable-user",
            Command::Admin(AdminAction::SetDisabled {
                username: "bob".into(),
                disabled: true,
            }),
        ),
        (
            Confirm::RevokeSession {
                id: "s1".into(),
                username: "bob".into(),
            },
            "End the session of 'bob'?",
            "app-settings-revoke-session",
            Command::Admin(AdminAction::RevokeSession {
                id: "s1".into(),
                username: "bob".into(),
            }),
        ),
        (
            Confirm::BreakLock {
                project: "Car".into(),
            },
            "Break the edit lock of 'Car'?",
            "app-settings-break-lock",
            Command::BreakLock,
        ),
        (
            Confirm::DeleteProject {
                id: "p1".into(),
                project: "Car".into(),
            },
            "Delete project 'Car' with its history and baselines, for every user? This cannot be undone.",
            "app-settings-delete-project",
            Command::DeleteProject("p1".into()),
        ),
        (
            Confirm::PasswordLoginOff,
            "Turn off password login for everyone?",
            "app-settings-password-login-off",
            Command::Admin(AdminAction::SetPasswordLogin { enabled: false }),
        ),
    ];
    for (confirm, title, action, command) in cases {
        assert_eq!(confirm.title(&c), title);
        assert_eq!(confirm.action_id(), action);
        assert!(confirm.command() == command, "command of {action}");
    }
}

#[test]
fn debug_hides_the_reset_password() {
    let confirm = Confirm::ResetPassword {
        username: "bob".into(),
        password: "secret one".into(),
    };
    let text = format!("{confirm:?}");
    assert!(!text.contains("secret one"));
    assert!(text.contains("bob"));
}

#[test]
fn change_password_checks_in_order_and_does_not_trim() {
    assert_eq!(change_password("", "a", "a"), Err(FormError::EmptyCurrent));
    assert_eq!(change_password("c", "", ""), Err(FormError::EmptyNew));
    assert_eq!(change_password("c", "a", "b"), Err(FormError::Mismatch));
    assert!(
        change_password("c", " a", " a")
            == Ok(Command::ChangePassword {
                current: "c".into(),
                new: " a".into(),
            })
    );
}

#[test]
fn create_user_trims_the_name_and_falls_back_to_it() {
    assert_eq!(
        create_user("  ", "Bob", "pw", false),
        Err(FormError::EmptyUsername)
    );
    assert_eq!(create_user("bob", "", "", false), Err(FormError::EmptyNew));
    assert!(
        create_user(" bob ", "  ", "pw", true)
            == Ok(Command::Admin(AdminAction::CreateUser {
                username: "bob".into(),
                display_name: "bob".into(),
                password: "pw".into(),
                admin: true,
            }))
    );
}

fn online() -> SignInView {
    SignInView {
        stage: Stage::Online,
        server_name: "Test server".into(),
        server_url: "https://tara.example".into(),
        transport: "auto".into(),
        user: "admin".into(),
        ..SignInView::default()
    }
}

#[test]
fn account_lines_say_who_how_and_where() {
    let c = en();
    assert_eq!(
        account_lines(None, None, &c),
        vec!["Not signed in to a company server."]
    );
    let saved = SignInView {
        stage: Stage::ChooseServer,
        server_url: "https://tara.example".into(),
        ..SignInView::default()
    };
    assert_eq!(
        account_lines(Some(&saved), None, &c),
        vec![
            "Not signed in to a company server.",
            "Saved server: https://tara.example"
        ]
    );
    let me = Me {
        subject: "admin".into(),
        display_name: "Admin".into(),
        admin: true,
        method: "password".into(),
    };
    assert_eq!(
        account_lines(Some(&online()), Some(&me), &c),
        vec![
            "Signed in as Admin (admin)",
            "Sign-in method: user name and password",
            "Server: Test server (auto)"
        ]
    );
    assert_eq!(
        account_lines(Some(&online()), None, &c),
        vec!["Signed in as admin (admin)", "Server: Test server (auto)"]
    );
}

fn local(editing: bool, grace: bool, days_left: Option<u64>) -> LocalLicense {
    LocalLicense {
        customer: "Example".into(),
        editing,
        grace,
        days_left,
        community: false,
    }
}

#[test]
fn license_lines_prefer_the_server_then_the_file() {
    let c = en();
    let no_license = ConnectionView::Online {
        server_version: "1".into(),
        engine_ok: true,
        ai_enabled: false,
        license: None,
    };
    assert_eq!(
        license_lines(Some(&no_license), None, &c),
        vec!["This server reports no license."]
    );
    assert_eq!(
        license_lines(None, None, &c),
        vec!["No license file is open."]
    );
    assert_eq!(
        license_lines(None, Some(&LocalLicense::community()), &c)[0],
        "Community edition"
    );
    assert_eq!(
        license_lines(None, Some(&local(true, false, Some(12))), &c),
        vec!["Licensed to Example", "Valid for 12 more days."]
    );
    assert_eq!(
        license_lines(None, Some(&local(true, true, Some(3))), &c)[1],
        "The paid period is over. Editing works for 3 more days."
    );
    assert_eq!(
        license_lines(None, Some(&local(false, false, None)), &c)[1],
        "The license has expired. Projects can be read, not changed."
    );
    let day = 86_400;
    let info = LicenseInfo {
        state: State::Active.into(),
        customer: "Example".into(),
        seats: 4,
        seats_used: 1,
        expires_at: 20_000 * day,
        grace_ends_at: 20_030 * day,
        features: vec![],
    };
    let view = LicenseView::from_info(&info, 19_000 * day);
    assert!(view.is_some());
    let server = ConnectionView::Online {
        server_version: "1".into(),
        engine_ok: true,
        ai_enabled: false,
        license: view,
    };
    let lines = license_lines(Some(&server), None, &c);
    assert_eq!(lines[0], "Licensed to Example");
    assert_eq!(lines[1], "1 of 4 seats in use");
}

const IDS: [&str; 50] = [
    "app-settings-title",
    "app-settings-search",
    "app-settings-accounts",
    "app-settings-license",
    "app-settings-administration",
    "app-settings-project",
    "app-settings-signed-in-as",
    "app-settings-server",
    "app-settings-change-password",
    "app-settings-sign-out",
    "app-settings-license-seats",
    "app-settings-license-expiry",
    "app-settings-password-login",
    "app-settings-users",
    "app-settings-sessions",
    "app-settings-event-log",
    "app-settings-members",
    "app-settings-edit-lock",
    "app-settings-audit-check",
    "app-settings-confirm-delete-user",
    "app-settings-confirm-reset-password",
    "app-settings-confirm-disable-user",
    "app-settings-confirm-revoke-session",
    "app-settings-confirm-break-lock",
    "app-settings-confirm-password-login-off",
    "app-settings-delete-user",
    "app-settings-reset-password",
    "app-settings-disable-user",
    "app-settings-revoke-session",
    "app-settings-break-lock",
    "app-settings-password-login-off",
    "app-settings-error-current",
    "app-settings-error-new",
    "app-settings-error-mismatch",
    "app-settings-error-username",
    "app-settings-error-member",
    "app-settings-not-signed-in",
    "app-settings-saved-server",
    "app-settings-signed-in-line",
    "app-settings-method-line",
    "app-settings-method-password",
    "app-settings-method-oidc",
    "app-settings-method-development",
    "app-settings-server-line",
    "app-settings-no-server-license",
    "app-settings-local-licensed",
    "app-settings-local-expired",
    "app-settings-local-grace",
    "app-settings-local-valid",
    "app-settings-no-license",
];

#[test]
fn every_id_resolves_in_every_language() {
    for language in [Language::En, Language::Ja, Language::Pseudo] {
        let catalog = Catalog::load(language);
        for id in IDS {
            let text = catalog.tr(id);
            assert!(!text.starts_with('['), "{id} missing in {language:?}");
        }
    }
}

#[test]
fn form_errors_have_their_message_ids() {
    assert_eq!(
        FormError::EmptyCurrent.message_id(),
        "app-settings-error-current"
    );
    assert_eq!(FormError::EmptyNew.message_id(), "app-settings-error-new");
    assert_eq!(
        FormError::Mismatch.message_id(),
        "app-settings-error-mismatch"
    );
    assert_eq!(
        FormError::EmptyUsername.message_id(),
        "app-settings-error-username"
    );
    assert_eq!(
        FormError::EmptyMember.message_id(),
        "app-settings-error-member"
    );
}

#[test]
fn roles_member_keys_and_labels() {
    assert_eq!(ROLE_KEYS, aegis_server::access::ROLE_NAMES);
    assert_eq!(
        role_label_id("project_owner"),
        "app-settings-role-project-owner"
    );
    assert_eq!(member_key(" bob ", false), Ok("user:bob".to_owned()));
    assert_eq!(
        member_key("tara-team", true),
        Ok("group:tara-team".to_owned())
    );
    assert_eq!(member_key("  ", false), Err(FormError::EmptyMember));
    let groups = [
        (None, "app-settings-events-all"),
        (Some(EventGroup::Logins), "app-settings-events-logins"),
        (Some(EventGroup::Exports), "app-settings-events-exports"),
        (
            Some(EventGroup::AdminActions),
            "app-settings-events-admin-actions",
        ),
        (Some(EventGroup::Other), "app-settings-events-other"),
    ];
    for (group, id) in groups {
        assert_eq!(event_group_label_id(group), id);
    }
    for language in [Language::En, Language::Ja, Language::Pseudo] {
        let catalog = Catalog::load(language);
        let roles = ROLE_KEYS.iter().map(|k| role_label_id(k));
        let chips = groups
            .iter()
            .map(|(g, _)| event_group_label_id(*g).to_owned());
        for id in roles.chain(chips) {
            let text = catalog.tr(&id);
            assert!(!text.starts_with('['), "{id} missing in {language:?}");
        }
    }
}

const EN: &str = include_str!("../locales/en/main.ftl");

#[test]
fn every_job_213_id_resolves_in_ja_and_pseudo() {
    let mut lines = EN.lines();
    assert!(
        lines.any(|l| l == "# App settings (job 213)"),
        "the job-213 block heading is missing"
    );
    let ids: Vec<&str> = lines
        .filter_map(|l| l.split_once(" =").map(|(id, _)| id))
        .filter(|id| id.starts_with("app-settings-"))
        .collect();
    assert!(ids.len() >= 90, "only {} ids collected", ids.len());
    for id in [
        "app-settings-check-audit",
        "app-settings-reset-password-field",
        "app-settings-sign-out-close-project",
    ] {
        assert!(ids.contains(&id), "{id} not collected");
    }
    let ja = Catalog::load(Language::Ja);
    let pseudo = Catalog::load(Language::Pseudo);
    for id in ids {
        assert!(!ja.tr(id).starts_with('['), "{id} missing in ja");
        assert!(!pseudo.tr(id).starts_with('['), "{id} missing in pseudo");
    }
}

#[test]
fn rename_project_trims_and_needs_a_name_then_the_lock() {
    assert!(rename_project("  Car  ", true) == Ok(Command::RenameProject("Car".into())));
    assert_eq!(
        rename_project("   ", false).err(),
        Some(FormError::EmptyProjectName)
    );
    assert_eq!(
        rename_project("   ", true).err(),
        Some(FormError::EmptyProjectName)
    );
    assert_eq!(
        rename_project("Car", false).err(),
        Some(FormError::NotEditing)
    );
    let c = en();
    for e in [FormError::EmptyProjectName, FormError::NotEditing] {
        let text = c.tr(e.message_id());
        assert!(!text.starts_with('['), "{e:?} has no text");
    }
}

/// The ids job 229 added.
const JOB_229_IDS: [&str; 10] = [
    "app-settings-project-name",
    "app-settings-project-name-field",
    "app-settings-rename-project",
    "app-settings-rename-needs-edit",
    "app-settings-delete-project",
    "app-settings-delete-project-note",
    "app-settings-confirm-delete-project",
    "app-settings-error-project-name",
    "app-settings-error-not-editing",
    "server-delete",
];

#[test]
fn every_job_229_id_resolves_in_every_language() {
    for language in [Language::En, Language::Ja, Language::Pseudo] {
        let catalog = Catalog::load(language);
        for id in JOB_229_IDS {
            let text = catalog.tr(id);
            assert!(!text.starts_with('['), "{id} missing in {language:?}");
        }
        let title = catalog.tr_with("app-settings-confirm-delete-project", &[("project", "Car")]);
        assert!(title.contains("Car"), "{title} in {language:?}");
    }
}
