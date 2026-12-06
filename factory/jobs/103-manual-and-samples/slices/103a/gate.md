GATE: FAIL
Slice: 103a  Base: 20f0f7c187e320c2b955b92657f438e59c07550a

- command failed: scripts/ci.sh
- command failed: cargo test --locked -p aegis-client --test manual_samples

Diff: 0 counted lines, 40 files
FAIL scripts/ci.sh
```
      test japanese_text_finds_items ... ok
      test search_is_bounded_by_the_query_length ... ok
      test facet_choices_narrow_the_list_and_toggle_off ... ok
      test the_preview_shows_a_suggested_attack_type ... ok
      test catalog_pick_tracks_the_same_catalog_across_filtering_and_clears_when_filtered_out ... ok
      test the_preview_shows_the_outline_notes_and_license ... ok
      
      test result: ok. 7 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
      
           Running tests/license_file.rs (/Users/lamda/Documents/GitHub/AegisTARA/target/debug/build/aegis-client/885962c1b1afa14f/out/license_file-885962c1b1afa14f)
      
      running 8 tests
      test empty_text_is_refused ... ok
      test a_license_in_grace_still_allows_editing ... ok
      test a_license_signed_by_another_key_is_refused ... ok
      test a_missing_file_names_its_path ... ok
      test a_file_over_the_cap_is_refused ... ok
      test an_expired_license_is_read_only ... ok
      test an_active_license_allows_editing_and_counts_the_days ... ok
      test a_license_from_the_future_is_not_valid_yet ... ok
      
      test result: ok. 8 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
      
           Running tests/management_summary.rs (/Users/lamda/Documents/GitHub/AegisTARA/target/debug/build/aegis-client/bd2594a9a92a3ca4/out/management_summary-bd2594a9a92a3ca4)
      
      running 3 tests
      test without_reviews_matches_the_executive_summary ... ok
      test ready_reviews_reuse_the_localized_export_table ... ok
      test review_status_uses_localized_muted_paragraphs ... ok
      
      test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s
      
           Running tests/manual_samples.rs (/Users/lamda/Documents/GitHub/AegisTARA/target/debug/build/aegis-client/8d3b9dcd58a42bc4/out/manual_samples-8d3b9dcd58a42bc4)
      
      running 2 tests
      test manual_links_and_screenshot_files ... FAILED
      test shipped_samples_open_and_evaluate ... FAILED
      
      failures:
      
      ---- manual_links_and_screenshot_files stdout ----
      
      thread 'manual_links_and_screenshot_files' (1522813) panicked at crates/aegis-client/tests/manual_samples.rs:218:61:
      en/start.png: not readable: No such file or directory (os error 2)
      note: run with `RUST_BACKTRACE=1` environment variable to display a backtrace
      
      ---- shipped_samples_open_and_evaluate stdout ----
      
      thread 'shipped_samples_open_and_evaluate' (1522814) panicked at crates/aegis-client/tests/manual_samples.rs:110:35:
      samples/en/ecu/: workspace does not open: workspace file "aegis.json" is for another methodology
      
      
      failures:
          manual_links_and_screenshot_files
          shipped_samples_open_and_evaluate
      
      test result: FAILED. 0 passed; 2 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s
      
      error: test failed, to rerun pass `-p aegis-client --test manual_samples`
1 step(s) failed in 8 crate(s): workspace/test
```
FAIL cargo test --locked -p aegis-client --test manual_samples
```
running 2 tests
test manual_links_and_screenshot_files ... FAILED
test shipped_samples_open_and_evaluate ... FAILED

failures:

---- manual_links_and_screenshot_files stdout ----

thread 'manual_links_and_screenshot_files' (1522829) panicked at crates/aegis-client/tests/manual_samples.rs:218:61:
en/start.png: not readable: No such file or directory (os error 2)
note: run with `RUST_BACKTRACE=1` environment variable to display a backtrace

---- shipped_samples_open_and_evaluate stdout ----

thread 'shipped_samples_open_and_evaluate' (1522830) panicked at crates/aegis-client/tests/manual_samples.rs:110:35:
samples/en/ecu/: workspace does not open: workspace file "aegis.json" is for another methodology


failures:
    manual_links_and_screenshot_files
    shipped_samples_open_and_evaluate

test result: FAILED. 0 passed; 2 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s

    Finished `test` profile [optimized + debuginfo] target(s) in 0.19s
     Running tests/manual_samples.rs (/Users/lamda/Documents/GitHub/AegisTARA/target/debug/build/aegis-client/c8bd01613fe043e4/out/manual_samples-c8bd01613fe043e4)
error: test failed, to rerun pass `-p aegis-client --test manual_samples`
```
