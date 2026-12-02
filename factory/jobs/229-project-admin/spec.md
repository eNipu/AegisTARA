## Title

229-project-admin: Server projects in GPUI: rename and delete a server project, and add the sample TARA to a server project, as the Slint app did (D44)

## Design Reference

- `docs/decisions.md` D44: "server project rename and delete, and the sample project on a server (229)" is listed as missing from the GPUI app until this job lands. ADR `docs/adr/0077-gpui-replaces-slint.md`.
- `docs/engineering-standards.md` section 11 rule 1: delete project cannot be undone, so it asks first.
- What the Slint app did (branch `slint-shell`, `crates/aegis-shell/ui/app.slint` lines 1331, 1332, 1346, 1808; `crates/aegis-shell/src/controller.rs` lines 1066-1084): "Rename project…" while editing; "Add the sample TARA" while editing an empty project (menu item and a button on the empty project); "Delete project…" for administrators, with a confirmation.
- Session code already on `master`, reused unchanged: `crates/aegis-client/src/session.rs` `Command::RenameProject(String)` (line 2579, needs the edit lock), `Command::DeleteProject(String)` (line 2595), `Command::CreateSample` (line 2782, refuses a project with assets), results handled at lines 1041-1065 (rename updates `projects` and the open `entry.name`; delete removes the project from `projects` and closes it when open). Connection calls: `crates/aegis-client/src/connection.rs` lines 323-357. Server rules (`crates/aegis-proto/proto/aegis/v1/aegis.proto` lines 121-126): rename needs the edit lease; delete is admin only and refused while someone holds the lease.
- GPUI homes: App settings Project category (`crates/aegis-workbench/src/app/app_settings_project.rs`, rules in `crates/aegis-client/src/app_settings.rs`), the start screen server column (`crates/aegis-workbench/src/app/server.rs`), the workbench server link (`crates/aegis-workbench/src/app/hosted.rs`), the command table (`crates/aegis-client/src/command_table.rs`), the Overview tab (`crates/aegis-workbench/src/app/overview_tab.rs`), the sample (`crates/aegis-client/src/sample.rs`).

## Problem & Goal

Since D44 a server project in the GPUI app cannot be renamed or deleted, and a new empty server project cannot be filled with the sample TARA. Administrators must ask for database work to clean up test projects, a project keeps a wrong or provisional name forever, and a consultant demoing or training on a customer's own server has to type a whole example by hand.

After this job:
- **Rename**: App settings, Project access, has a Project name section. While the user holds the edit lock, typing a name and pressing Rename renames the project on the server; the window title, Overview and start-screen list show the new name. Without the lock the button is off and a line says to press Edit first.
- **Delete** (administrators only): on the start screen each server project row has Delete, and App settings, Project access has Delete project for the open project. Both ask first ("cannot be undone"). After the server deletes the open project, the window goes back to the start screen and the project is gone from the list.
- **Sample**: a command "Add the sample TARA" (palette) and a button on the Overview fill an empty server project with the sample TARA while the user holds the edit lock. The Overview button appears only when the project has no assets and its methodology has a sample; the palette entry is always listed and, in any other case, refuses with a note saying why.

Business value (P7): admins clean up without database access (fewer support calls for the consultancy); project names follow the customer's naming without recreating projects and losing history; the sample makes a customer's own server demo-ready in one click, which is how the consultancy sells and trains. Each moving part earns its place: the rename and delete rules sit in the toolkit-free `app_settings` module so they are tested without a window; the confirmation reuses the existing `Confirm` type, so delete has one wording in both places; the "project gone" handling in the workbench is needed so a deleted project never stays on screen as if it existed.

## Acceptance Criteria

1. `aegis_client::app_settings::rename_project(name, editing)` returns `Command::RenameProject(trimmed)` for a non-empty trimmed name while editing, `FormError::NotEditing` without the lock and `FormError::EmptyProjectName` for a blank name (blank checked first). Check: `cargo test --locked -p aegis-client --test app_settings`.
2. `Confirm::DeleteProject { id, project }` has the title "Delete project '<name>' with its history and baselines, for every user? This cannot be undone.", the button `app-settings-delete-project` and the command `Command::DeleteProject(id)`. Check: `aegis-client --test app_settings`.
3. Against an in-process server: an admin who holds the edit lock renames the open project in App settings; the server's project list, the workbench `project_name()` and the start screen list show the new name; a blank name shows "Type a project name." and sends nothing; without the lock the rename is refused with the not-editing message. Check: `cargo test --locked -p aegis-workbench --test server_projects`.
4. An admin deletes the open (read-only) project from App settings after confirming: the workbench is replaced by the start screen and the project is no longer in the server's list. Check: `server_projects`.
5. An admin deletes a project from the start-screen list: the Delete button asks first (a prompt is pending), Cancel keeps the project, the Delete answer removes it from the list and from the server. A non-admin sees no Delete button: the `("server-delete", ix)` buttons render only when `ServerPane::is_admin()` is true, and the test checks `is_admin()` is false for a non-admin (the render gate itself is checked by review). Check: `server_projects`.
6. While editing an empty ISO/SAE 21434 server project, the Overview offers the sample and `add-sample` fills the project; reopening the project from the server shows the same asset count as the sample ops produce on an empty project (computed independently with `sample_ops` and a local `Workspace`). A second `add-sample` changes nothing and leaves a note. Read-only, the command is refused with the read-only reason and nothing is sent; in a local project (any workbench without a server link) it leaves the note "The sample TARA can be added to server projects only." Check: `cargo test --locked -p aegis-workbench --test server_sample`.
7. `can_add_sample` is true for an empty ISO/SAE 21434 project and an empty EU CRA project, false after the sample is applied, and false for an empty STRIDE project (no sample). Check: `cargo test --locked -p aegis-client --test sample_offer`.
8. Every new Fluent id exists in `en`, `ja` and `pseudo`, and the `{ $project }` placeholder is kept in every language; the command table has 46 commands, each with a label, tooltip, icon and handler. Check: `cargo test --locked -p aegis-client --test app_settings` (229a ids), `--test sample_offer` (`workbench-sample-*` ids), `--test command_table` (command ids, all languages) and `cargo test --locked -p aegis-workbench --test command_wiring`.
9. `scripts/ci.sh` passes for the whole workspace after the last slice.

## Decisions

- Rename lives in App settings, Project access (not inline on the Overview): GPUI has no text prompt, the category already exists for the open server project and holds its other admin actions; an inline title editor costs more and adds a second edit path.
- Delete is offered in two places (start-screen list and App settings) because admins clean up projects they do not want to open; both use the same `Confirm::DeleteProject` wording.
- The start-screen delete uses the OS prompt (`window.prompt`), as the workbench's leave dialog does; App settings uses its existing in-window confirm strip.
- The client does not pre-check "someone holds the lease" before delete: the server refuses and the session shows "Could not delete the project: …"; a second check could only disagree with the server.
- When the session has no open project while the workbench shows a server project and is not leaving, the workbench goes back to the start screen (delete, sign-out by expiry). A missing project must never stay on screen as editable.
- The sample is server only in this job: local projects open the built-in sample from the start screen already.
- After the open project is deleted, an open App settings window stays open and simply shows the categories for "no server project" (the existing category rules); no extra closing logic.
- The category keeps its label "Project access"; its search items gain "Project name" and "Delete project".

## Out of scope

- Renaming local folders (the folder name is the project name).
- Deleting projects in bulk, undeleting, or archiving.
- Breaking someone else's lease in order to delete (job 213 already offers Break lock).
- Samples for methodologies without one (STRIDE).
- Changes to the server, the session, the proto or the snapshot format.
