-- Schema v2: revision history, todo transitions, and the full-text index.
-- The v1 snapshot tables keep their columns; only two columns are added.
ALTER TABLE workflow ADD COLUMN skill TEXT NOT NULL DEFAULT 'impy' CHECK (skill <> '');
ALTER TABLE workflow ADD COLUMN revision INTEGER NOT NULL DEFAULT 1 CHECK (revision >= 1);

-- Append-only: one complete document per save. seq is the rowid the FTS index
-- points at, so it must never be reused for a different row.
-- The history tables deliberately do NOT use ON DELETE CASCADE: a v1-style
-- "DELETE FROM workflow" must fail with a foreign-key error instead of silently
-- wiping the revision history. The writer upserts the workflow row.
CREATE TABLE workflow_revision (
    seq INTEGER PRIMARY KEY,
    workflow_id TEXT NOT NULL REFERENCES workflow(workflow_id),
    revision INTEGER NOT NULL CHECK (revision >= 1),
    skill_version TEXT,
    saved_at TEXT NOT NULL,
    document TEXT NOT NULL CHECK (json_valid(document)),
    search_text TEXT NOT NULL CHECK (length(search_text) > 0),
    change TEXT,
    UNIQUE (workflow_id, revision)
);

-- Derived from consecutive revisions; rebuildable with `impy reindex`.
-- 'removed' marks a todo dropped from the plan between two revisions.
CREATE TABLE todo_transition (
    workflow_id TEXT NOT NULL REFERENCES workflow(workflow_id),
    revision INTEGER NOT NULL,
    todo_id TEXT NOT NULL,
    from_status TEXT,
    to_status TEXT NOT NULL CHECK (to_status IN ('pending', 'running', 'completed', 'blocked', 'skipped', 'removed')),
    at TEXT NOT NULL,
    note TEXT,
    PRIMARY KEY (workflow_id, revision, todo_id)
);
CREATE INDEX todo_transition_to ON todo_transition(to_status, at);

-- Full-text index over the flattened text of every revision. External content:
-- the text lives in workflow_revision, kept in sync by triggers.
CREATE VIRTUAL TABLE workflow_revision_fts USING fts5(
    search_text,
    content = 'workflow_revision',
    content_rowid = 'seq',
    tokenize = 'trigram'
);
CREATE TRIGGER revision_ai AFTER INSERT ON workflow_revision BEGIN
    INSERT INTO workflow_revision_fts(rowid, search_text) VALUES (new.seq, new.search_text);
END;
CREATE TRIGGER revision_ad AFTER DELETE ON workflow_revision BEGIN
    INSERT INTO workflow_revision_fts(workflow_revision_fts, rowid, search_text)
    VALUES ('delete', old.seq, old.search_text);
END;
