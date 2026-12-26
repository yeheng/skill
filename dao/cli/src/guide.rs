//! The checkpoint mechanics the skill text used to carry. SKILL.md keeps the
//! policy; `impy guide` prints this.

pub const GUIDE: &str = r#"impy guide: how to checkpoint a workflow

The default store is <skill-root>/state/workflow.sqlite3. The skill root is the parent of the
`bin` directory that holds this binary. Use `IMPY_STATE_DIR` to keep state in a private directory
outside a replaceable installation. `impy info` prints the resolved path, version and counts.
After renaming impy to dao, if dao/state/workflow.sqlite3 is absent and the sibling
impy/state/workflow.sqlite3 exists, reads and writes continue there with a warning.
An explicit IMPY_STATE_DIR takes precedence. If both databases exist, dao wins by default.
To relocate the old store, stop all writers and move the whole state directory, including
SQLite sidecars, to an unused location. Set IMPY_STATE_DIR to its absolute path and check
`impy info` and `impy validate ID` before resuming. Never overwrite an existing store.
Exit code 4 reports an unsupported schema. Use `impy upgrade-db` for version 1.
The first write with dependencies upgrades v2 to v3 in the same transaction. Older CLIs
cannot use v3. Update all writers first and keep a consistent backup if rollback is needed.

Save the plan before executing it and record results as each todo changes:

  impy save [FILE|-] --expect-revision 0    create a checkpoint and refuse an existing id
  impy save [FILE|-] --expect-revision N    replace the snapshot only if N is still current
  impy patch ID --expect-revision N --ops '<json array>'
                                            change only the named todos; N is the revision that
                                            `impy show ID` prints
  impy validate ID | impy validate --doc [FILE]    check before a final save and before resuming
  impy show ID [--revision N]               show the document with its revision header
  impy ready ID [--format json]             read validated tasks grouped by availability
  impy find WORKSPACE | impy list | impy search "text"    locate a previous workflow
  impy migrate FILE                         import one legacy JSON document

To resume, confirm the database path with `impy info`. Use the reported workflow id or look up
the absolute workspace with `impy find WORKSPACE`. If several checkpoints match, select by goal,
status and revision. Read `impy show ID` and run `impy validate ID --format json`. If the validation
revision and show header differ, reread the checkpoint. Compare the recorded baseline, worktree
changes, constraints and blockers with the current environment before executing the next action.
Reconcile the latest user request with the goal, acceptance criteria and remaining work.
Recheck results invalidated by changed code, dependencies or requirements before claiming success.
For a revision conflict, reread and apply only updates still valid for the new revision.
If the snapshot or revision number disagrees with history, both save and patch refuse
the update. Preserve the database and inspect `impy history ID` and `impy show ID --revision N`
before recovering a verified copy in a separate state directory.

Record the observed result for each acceptance criterion. Use skipped only for cancelled,
superseded or inapplicable work, with a reason. Required checks that cannot run stay blocked
with a recovery action. Complete the workflow only when every current requirement is met.
Validation checks record integrity. Review skipped warnings even when valid is true.

`save` and `migrate` resolve relative workspace paths from the command's working directory.
Older relative paths remain accessible by workflow id. To bind one to a workspace, confirm its
owner, put that workspace's absolute path in the document, and save against the shown revision.
Workspace-scoped queries exclude these legacy entries until they have been bound.

Document: one JSON object, parsed strictly. Unknown fields are rejected. The following fields
are required, including the null ones.

  workflow_id, goal, workspace    non-empty strings; use the absolute workspace path
  status                          running | blocked | interrupted | completed | cancelled
  created_at, updated_at          RFC 3339 with a timezone, for example 2026-12-11T09:30:00+08:00
  baseline, constraints           arrays of non-empty strings; both may be empty
  next_action                     a string, or null when the workflow is completed or cancelled.
                                  An exact match for a finished todo ID raises a warning.
  todos                           at least one; each has id, action, status, acceptance, updated_at, note
  todo.status                     pending | running | completed | blocked | skipped
  todo.note                       a string or null; required and non-empty once the todo is
                                  completed, blocked or skipped

Optionally give a todo "depends_on":["todo-1","todo-2"] for direct prerequisites in this
workflow. Missing or [] means independent. IDs must exist and be distinct, with no self
links or cycles. Only completed prerequisites allow running or completed work. A skipped
prerequisite still blocks dependents until you explicitly revise their dependencies.

`ready` lists pending tasks with satisfied dependencies as ready, other pending tasks as
waiting with unmet IDs, and blocked and running tasks separately. Terminal workflows have
no available tasks. Text output escapes control characters. Use --format json for the
original field values. This command never starts work or changes workflow status.

The full schema is references/workflow.schema.json. A minimal document:

  {"workflow_id":"wf-1","goal":"...","workspace":"/path","status":"running",
   "created_at":"2026-12-11T09:30:00+08:00","updated_at":"2026-12-11T09:30:00+08:00",
   "baseline":[],"constraints":[],"next_action":"todo-1",
   "todos":[{"id":"todo-1","action":"...","status":"pending","acceptance":"...",
             "updated_at":"2026-12-11T09:30:00+08:00","note":null}]}

Patch operations are a JSON array applied in order; a stale --expect-revision exits 3:

  [{"op":"todo.set","id":"todo-1","status":"completed","note":"cargo test: 35 passed"},
   {"op":"next_action","value":null},
   {"op":"workflow.status","value":"completed"}]

Other operations include todo.add, which accepts id, action, acceptance, and an optional after id.
todo.set leaves omitted fields alone, accepts null to clear a note, and defaults updated_at to now.
Both accept depends_on. Use [] to clear it. Order in the list does not imply a dependency.
Reopen invalidated running or completed descendants in the same patch as their prerequisite,
then recheck them. For example, to add a dependency to a pending task:

  [{"op":"todo.set","id":"todo-2","depends_on":["todo-1"]}]

The validator rejects empty required strings, duplicate todo ids, a completed workflow with
unresolved todos, a terminal workflow that still has a next_action, an unfinished workflow
without one, created_at after updated_at, documents over 256 KiB, fields over 16 KiB, and text
that looks like a secret. It checks the recorded state, not whether a note proves its
acceptance criterion.

Exit codes: 0 ok · 1 invalid input or usage · 2 not found · 3 revision conflict ·
4 unsupported schema · 5 I/O or database failure.
"#;
