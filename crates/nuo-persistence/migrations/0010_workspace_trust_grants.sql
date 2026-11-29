-- Workspace trust grants, one row per decided asset domain (ADR-0274, RFC-0007
-- Phase 2's first vertical slice).
--
-- Before this table, every trust decision was a whole-value overwrite of a
-- serialized map in `kv_store`: `trust_domains`, `deny_domains`, and
-- `revoke_workspace` each read the map, mutated one entry, and wrote the entire
-- map back. The single-writer actor serialized the *writes* and lost one of the
-- *updates*, which is the lost-update anomaly ADR-0212 already fixed for
-- permission rules one table over. Here the granting act is one statement, so
-- the shape that loses an update no longer exists in the code.
--
-- `(workspace_key, domain)` is the identity of one decision. `digest` is the
-- content fingerprint the decision was made against; a mismatch against the
-- bytes on disk is what turns a grant into `Changed` (the state machine lives in
-- `workspace_security.rs`, not here — this table is only the durable record).
CREATE TABLE workspace_trust_grants (
    workspace_key TEXT NOT NULL,
    domain        TEXT NOT NULL,
    effect        TEXT NOT NULL CHECK (effect IN ('granted', 'denied')),
    digest        TEXT NOT NULL,
    -- 0 means "no lease". A granted row carries the 30-day re-attestation
    -- deadline; a denied row carries 0, because a refusal has no expiry — it
    -- stands until the content moves.
    expires_at_s  INTEGER NOT NULL DEFAULT 0 CHECK (expires_at_s >= 0),
    decided_at_s  INTEGER NOT NULL CHECK (decided_at_s >= 0),
    PRIMARY KEY (workspace_key, domain)
);

-- Revocation is by workspace, so the lookup is by workspace key.
CREATE INDEX workspace_trust_grants_by_workspace
    ON workspace_trust_grants (workspace_key);
