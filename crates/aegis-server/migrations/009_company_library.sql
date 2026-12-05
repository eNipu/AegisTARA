CREATE TABLE aegis_company_library (
    org_id          UUID    NOT NULL,
    item_id         UUID    NOT NULL,
    source_project  UUID    NOT NULL,
    author          TEXT    NOT NULL,
    status          TEXT    NOT NULL CHECK (status IN ('draft', 'approved', 'deprecated')),
    uses            BIGINT  NOT NULL CHECK (uses >= 0),
    name            TEXT    NOT NULL,
    kind            JSONB   NOT NULL,
    facets          JSONB   NOT NULL,
    pack            BYTEA   NOT NULL CHECK (octet_length(pack) <= 65536),
    PRIMARY KEY (org_id, item_id)
);
