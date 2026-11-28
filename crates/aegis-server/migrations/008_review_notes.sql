-- AegisTARA server schema, migration 8 (review notes, REV-01 and REV-02).
--
-- Append-only and hash chained, apart from the op log: a note never changes a
-- project's content or a baseline.

CREATE TABLE aegis_review_note (
    project_id  uuid    NOT NULL REFERENCES aegis_project (project_id) ON DELETE CASCADE,
    ordinal     bigint  NOT NULL CHECK (ordinal > 0),
    entry_id    uuid    NOT NULL,
    thread_id   uuid    NOT NULL,
    kind        text    NOT NULL CHECK (kind IN ('note', 'resolve', 'reopen')),
    target      text    NOT NULL,
    op_seq      bigint  NOT NULL CHECK (op_seq >= 0),
    author      text    NOT NULL,
    created_ms  bigint  NOT NULL CHECK (created_ms >= 0),
    body        text    NOT NULL,
    hash        bytea   NOT NULL CHECK (octet_length(hash) = 32),
    PRIMARY KEY (project_id, ordinal),
    UNIQUE (project_id, entry_id)
);
