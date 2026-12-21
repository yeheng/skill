-- Schema v1: verbatim from scripts/workflow.py (the legacy Python store).
-- Applied to a brand-new database before 0002, so every v2 database reaches the
-- same shape whether it was initialized fresh or upgraded from v1.
CREATE TABLE IF NOT EXISTS workflow (
    workflow_id TEXT PRIMARY KEY CHECK (length(workflow_id) > 0),
    goal TEXT NOT NULL CHECK (length(goal) > 0),
    workspace TEXT NOT NULL CHECK (length(workspace) > 0),
    status TEXT NOT NULL CHECK (status IN ('running', 'blocked', 'interrupted', 'completed', 'cancelled')),
    created_at TEXT NOT NULL CHECK (length(created_at) > 0),
    updated_at TEXT NOT NULL CHECK (length(updated_at) > 0),
    next_action TEXT
);
CREATE TABLE IF NOT EXISTS baseline (
    workflow_id TEXT NOT NULL REFERENCES workflow(workflow_id) ON DELETE CASCADE,
    position INTEGER NOT NULL CHECK (position >= 0),
    value TEXT NOT NULL CHECK (length(value) > 0),
    PRIMARY KEY (workflow_id, position)
);
CREATE TABLE IF NOT EXISTS constraint_item (
    workflow_id TEXT NOT NULL REFERENCES workflow(workflow_id) ON DELETE CASCADE,
    position INTEGER NOT NULL CHECK (position >= 0),
    value TEXT NOT NULL CHECK (length(value) > 0),
    PRIMARY KEY (workflow_id, position)
);
CREATE TABLE IF NOT EXISTS todo (
    workflow_id TEXT NOT NULL REFERENCES workflow(workflow_id) ON DELETE CASCADE,
    position INTEGER NOT NULL CHECK (position >= 0),
    id TEXT NOT NULL CHECK (length(id) > 0),
    action TEXT NOT NULL CHECK (length(action) > 0),
    status TEXT NOT NULL CHECK (status IN ('pending', 'running', 'completed', 'blocked', 'skipped')),
    acceptance TEXT NOT NULL CHECK (length(acceptance) > 0),
    updated_at TEXT NOT NULL CHECK (length(updated_at) > 0),
    note TEXT,
    PRIMARY KEY (workflow_id, position),
    UNIQUE (workflow_id, id)
);
CREATE INDEX IF NOT EXISTS workflow_workspace ON workflow(workspace);
