## Title

Company library for hosted projects

## Design Reference

- `docs/requirements.md` LIB-05 through LIB-08 and D14 in `docs/decisions.md`
- `docs/engineering-standards.md` sections 1 and 2, especially P7
- Reuse the library item, insert, and drawer paths in `crates/aegis-model/src/library.rs`, `crates/aegis-client/src/library.rs`, and `crates/aegis-workbench/src/app/tree_tab.rs`. Extend the hosted paths in `crates/aegis-proto/proto/aegis/v1/aegis.proto` and `crates/aegis-server/src/service.rs`.

## Problem & Goal

Teams repeatedly author the same analysis. P7 justifies company-wide copies to cut rework, draft and approval controls to keep project material private until reviewed, deprecation to retire obsolete guidance, and usage counts to help owners prioritize maintenance. Facet suggestions explain what fits the active selection. Explicit save offers capture reusable work while the context is fresh. Text slots let the same template fit different projects without duplicating catalog entries.

## Acceptance Criteria

1. An authenticated writer can save the selected root, gate subtree, or step as a draft with interface, asset, and attack-type tags. The draft stays private to its author with source-project read access and to the source-project Methodology Owner. Only that role can approve a draft or deprecate an approved item. Approved items are available to company users with access to a hosted project. Deprecated items appear in a status list and are excluded from suggestions and new inserts. Another organization cannot list, fetch, publish, or count these items. Check with `cargo test --locked -p aegis-server --test company_library_rpc`.
2. PostgreSQL keeps library entries and their lifecycle across a restart. A committed hosted insertion counts once even if the submit response is lost and the same request is retried. Rejected edits, previews, undo, and redo add no count. A failed count update leaves the project batch uncommitted. Check with `cargo test --locked -p aegis-server --test company_library_rpc` and `AEGIS_TEST_DATABASE_URL=<test-db> cargo test --locked -p aegis-server --test postgres company_library`.
3. Suggestions show the approved items with the most distinct matching facet pairs first, use stable tie-breaks, and identify the actual matched facets in a “Why suggested” line. Missing-context and no-match cases yield no suggestions. A company template lists the required slots before insert and validates all replacements before applying the ordinary undoable copy with an origin note. Check with `cargo test --locked -p aegis-client --test company_library`.
4. The hosted tree drawer exposes the company list, state, usage and permitted lifecycle actions. A successful insert or qualifying tree bulk edit makes a dismissible “Save as library item” action available. Only submitting the reviewed draft form writes to the company catalog. Folder projects keep their existing local library. Check with `cargo test --locked -p aegis-workbench --test company_library_view`.

## Out of scope

System templates, external pack changes, company-library deletion, editing published content in place, changes to project snapshot, workspace or op formats, cross-organization sharing, and semantic search.

## Decisions

- Scope approval to the existing Methodology Owner membership on the source project, including a verified group membership. A global or project Admin needs an explicit Methodology Owner membership to publish. The existing admin-controlled assignment path supplies the grant.
- Keep company draft data outside the project. Save labels, topology and supported attack-type keys. Reject a branch that depends on shared steps, linked fragment references, or multiply parented nodes. Leave project links, conditions, ratings and other project-specific details behind and show the draft preview before the user shares it.
- Treat each company record as immutable content with a forward-only Draft → Approved → Deprecated lifecycle. Store a validated one-item library pack with a server-issued ID, fixed version 1 and company-internal license label. Preserve known source attribution in the pack sources and origin note. Adding entries requires an explicit confirmation that the material can be shared internally.
- Use company-only `{{slot-key}}` tokens in node labels, at most eight unique required slots. A fresh copy binds plain-text values at insert time. The existing pack format and built-in template behavior stay unchanged.
- Limit each organization to 128 retained entries, each at most 64 KiB including serialized pack metadata, and use the existing item limits of 256 nodes and 32 levels. List lightweight summaries and fetch the full pack on demand.
- Rank exact case-insensitive matches of normalized interface keys, linked asset names, and methodology attack-type keys. The project has no standalone asset-type field. Manually entered asset tags can match the linked asset name.
- Use a threshold of five effective edits in one tree-targeted bulk action. Offer to save the current selection after a confirmed hosted change. Clearing the selection, changing trees or closing the project clears the offer.
- Count accepted new company insert actions as cumulative reuse, including inserts subsequently undone. Keep the count in the same store transaction as the committed project edit. Treat the number as product usage data rather than an audit control.
- Separate storage, authorization, atomic accounting, client preparation, hosted session, and drawer wiring into six slices. This keeps the hosted state and GUI work within their individual line budgets and lets each land with its own checks.
