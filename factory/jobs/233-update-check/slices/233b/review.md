VERDICT: PASS
## For the owner
What changed: App settings now has an Updates page for every user (release running, update address, Check, Download, Show in folder), and a "Check for updates" command in the palette and the AegisTARA menu opens that page and checks.
Nothing checks on its own: no address means no request, there is no timer, and nothing checks at start or when the page opens. The saved installer is only shown in the file manager and never run.
Security pack chapters 1, 2 and 6 (English and Japanese) and ADR 0048 now describe this flow (DF-05, CR-10, Q-03/06/07/47/48/49).
Look at: crates/aegis-workbench/src/app/updates.rs:78-108 (check/download test for a runtime before start_check, so the state cannot get stuck at "Checking"; results come back over a channel drained in pump); crates/aegis-workbench/src/app/shell.rs:97-106 (the command opens the window, selects Updates without unwrap, then checks); crates/aegis-workbench/tests/update_view.rs:441-483 (the end-to-end test differs from the prompt; see Risk).
Risk: one gap in the GPUI test. The prompt wanted it to download the installer successfully, but signed manifests only allow https installer addresses, and the workbench has no TLS test dependency. So the GPUI test checks the command, the page and a real signed check over loopback, then a download that fails. It asserts that no file is left and the failure line is shown. A successful download (file saved, size and SHA-256 checked) is covered over TLS in crates/aegis-client/tests/update_panel.rs (slice 233a). The GPUI code passes success and failure results down the same path. Show in folder (cx.reveal_path) is untested and needs a screen: the owner should click it once. Without a tokio runtime (no server setup), Check is disabled and the command only opens the page. This is by design.
View: git -C factory/worktrees/233-update-check diff a8780b99e37848f1901afc8c9558f672b21a6d77..HEAD
## Findings
- none blocking. The builder asked the planner to choose between (a) accepting the failed-download test and (b) adding four TLS dev-dependencies to aegis-workbench. The reviewer recommends (a): the success path is already proven in 233a, and the GPUI wiring (Updates::download -> runtime -> Done::Downloaded -> pump -> finish_download) runs in this test.
- Note, not a defect: crates/aegis-workbench/src/app/updates.rs:59 set_panel swaps the panel while a check may still be running, so a late result would land on the new panel. Only tests call it.
## Lesson
[planner] Before writing a test fixture, check the signer's validation rules: a signed update manifest refuses any non-https artifact URL, so a plain-http loopback download test cannot be built in a crate without TLS test dependencies (job 233b).
NEXT: human
