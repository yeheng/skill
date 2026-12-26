//! SQLite storage: schema versions, the v1 → v2 upgrade, the write path that
//! appends a revision, the read paths, full-text search, reindex and prune.

use crate::error::AppError;
use crate::model::{self, Document, Transition, WorkflowStatus};
use rusqlite::{
    params, params_from_iter, Connection, OpenFlags, OptionalExtension, TransactionBehavior,
};
use std::collections::HashMap;
use std::fs::{self, DirBuilder, OpenOptions};
use std::io::ErrorKind;
use std::path::{Component, Path, PathBuf};
use std::str::FromStr;
use std::time::Duration;
use time::OffsetDateTime;

pub const SCHEMA_V2: i64 = 2;
pub const SCHEMA_V3: i64 = 3;

/// `change` value of the revision created for each workflow by the v1 → v2 upgrade.
pub const IMPORT_CHANGE: &str = "imported from v1";

/// Queries of at least this many characters use the FTS index; shorter ones fall
/// back to LIKE because the trigram tokenizer has no tokens below three.
const MIN_MATCH_CHARS: usize = 3;

const BUSY_TIMEOUT: Duration = Duration::from_millis(5000);
const V1_DDL: &str = include_str!("../migrations/0001_v1.sql");
const V2_DDL: &str = include_str!("../migrations/0002_revisions.sql");

/// Resolve one database for the entire command, including pre-rename installations.
pub fn db_path() -> Result<PathBuf, AppError> {
    Ok(std::path::absolute(state_dir()?.join("workflow.sqlite3"))?)
}

/// The directory that holds the database: `IMPY_STATE_DIR` when it is set,
/// otherwise `<skill-root>/state`. The skill root is the parent of the `bin`
/// directory that holds this binary, so the store travels with the skill
/// instead of living in `$HOME`. A binary that does not sit in a `bin`
/// directory has no skill root to derive and says so instead of guessing.
fn state_dir() -> Result<PathBuf, AppError> {
    if let Some(directory) = std::env::var_os("IMPY_STATE_DIR").filter(|value| !value.is_empty()) {
        return Ok(PathBuf::from(directory));
    }
    let executable = std::env::current_exe()?;
    let executable = std::fs::canonicalize(&executable).unwrap_or(executable);
    let bin = executable.parent().ok_or_else(|| {
        AppError::Io(format!(
            "{} has no parent directory; set IMPY_STATE_DIR to the directory that holds workflow.sqlite3",
            executable.display()
        ))
    })?;
    if bin.file_name().and_then(|name| name.to_str()) != Some("bin") {
        return Err(AppError::Io(format!(
            "{} is not inside a `bin` directory, so the skill root is unknown; set IMPY_STATE_DIR to the directory that holds workflow.sqlite3",
            executable.display()
        )));
    }
    let skill_root = bin.parent().ok_or_else(|| {
        AppError::Io(format!(
            "{} has no skill root above `bin`; set IMPY_STATE_DIR to the directory that holds workflow.sqlite3",
            executable.display()
        ))
    })?;
    let current = skill_root.join("state");
    if skill_root.ends_with("dao") && !current.join("workflow.sqlite3").try_exists()? {
        let legacy = skill_root.with_file_name("impy").join("state");
        if legacy.join("workflow.sqlite3").is_file() {
            eprintln!(
                "impy: using pre-rename store in {}. Set IMPY_STATE_DIR explicitly to select a store.",
                legacy.display()
            );
            return Ok(legacy);
        }
    }
    Ok(current)
}

pub struct Db {
    pub conn: Connection,
    pub path: PathBuf,
}

fn private_file(path: &Path, exclusive: bool) -> Result<(), std::io::Error> {
    if !exclusive {
        match fs::symlink_metadata(path) {
            Ok(metadata) if !metadata.is_file() => {
                return Err(std::io::Error::new(
                    ErrorKind::InvalidInput,
                    format!("{} must be a regular checkpoint file", path.display()),
                ));
            }
            Ok(_) => {}
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
    }
    let mut options = OpenOptions::new();
    options.write(true).create(true).create_new(exclusive);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let file = options.open(path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if file.metadata()?.permissions().mode() & 0o777 != 0o600 {
            file.set_permissions(fs::Permissions::from_mode(0o600))?;
        }
    }
    Ok(())
}

fn connect(path: PathBuf, flags: OpenFlags) -> Result<Db, AppError> {
    let conn = Connection::open_with_flags(&path, flags)?;
    conn.busy_timeout(BUSY_TIMEOUT)?;
    conn.pragma_update(None, "foreign_keys", "ON")?;
    Ok(Db { conn, path })
}

pub fn open_read() -> Result<Option<Db>, AppError> {
    let path = db_path()?;
    match fs::metadata(&path) {
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.into()),
        Ok(_) => connect(path, OpenFlags::SQLITE_OPEN_READ_ONLY).map(Some),
    }
}

fn open_write() -> Result<Db, AppError> {
    let path = db_path()?;
    let mut directories = DirBuilder::new();
    directories.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        directories.mode(0o700);
    }
    directories.create(path.parent().expect("absolute database path has a parent"))?;
    private_file(&path, false)?;
    connect(path, OpenFlags::SQLITE_OPEN_READ_WRITE)
}

fn user_version(conn: &Connection) -> Result<i64, AppError> {
    Ok(conn.query_row("PRAGMA user_version", [], |row| row.get(0))?)
}

fn journal_mode(conn: &Connection) -> Result<String, AppError> {
    Ok(conn.query_row("PRAGMA journal_mode", [], |row| row.get(0))?)
}

/// A writer tries to restore WAL if the database uses DELETE journal mode.
/// The store still works in DELETE mode if another connection holds a lock.
/// `info` reports the mode actually in effect.
fn set_wal(conn: &Connection) {
    let _ = conn.query_row("PRAGMA journal_mode=WAL", [], |row| row.get::<_, String>(0));
}

/// Opens the database for commands that write v2 data. An empty database
/// is initialized; a v1 database is refused with a pointer to `upgrade-db`.
pub fn open_write_v2() -> Result<Db, AppError> {
    let mut db = open_write()?;
    match user_version(&db.conn)? {
        0 => initialize(&mut db)?,
        SCHEMA_V2 | SCHEMA_V3 => set_wal(&db.conn),
        version => return Err(schema_error(&db.path, version)),
    }
    Ok(db)
}

pub fn open_read_v2() -> Result<Option<Db>, AppError> {
    let Some(db) = open_read()? else { return Ok(None) };
    match user_version(&db.conn)? {
        0 => Ok(None),
        SCHEMA_V2 | SCHEMA_V3 => Ok(Some(db)),
        version => Err(schema_error(&db.path, version)),
    }
}

fn schema_error(path: &Path, version: i64) -> AppError {
    if version == 1 {
        return AppError::UnsupportedSchema(format!(
            "{}: checkpoint schema version 1; run `impy upgrade-db` first",
            path.display()
        ));
    }
    AppError::UnsupportedSchema(format!("{}: unsupported checkpoint version {version}", path.display()))
}

/// A fresh database goes through the v1 DDL and then the v2 delta, so every v2
/// database has the same shape whether it was created new or upgraded.
fn initialize(db: &mut Db) -> Result<(), AppError> {
    let tx = db.conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    match user_version(&tx)? {
        0 => {
            tx.execute_batch(V1_DDL)?;
            tx.execute_batch(V2_DDL)?;
            tx.pragma_update(None, "user_version", SCHEMA_V2)?;
        }
        SCHEMA_V2 | SCHEMA_V3 => {}
        version => return Err(schema_error(&db.path, version)),
    }
    tx.commit()?;
    set_wal(&db.conn);
    Ok(())
}

pub enum Upgrade {
    Initialized,
    AlreadyCurrent(i64),
    Upgraded {
        workflows: usize,
        backup: Option<PathBuf>,
    },
}

/// Brings the database to schema v2. A v1 database is first copied with
/// VACUUM INTO, then migrated in one transaction, then switched to WAL.
pub fn upgrade(no_backup: bool) -> Result<(PathBuf, Upgrade), AppError> {
    let mut db = open_write()?;
    match user_version(&db.conn)? {
        0 => {
            initialize(&mut db)?;
            return Ok((db.path.clone(), Upgrade::Initialized));
        }
        version @ (SCHEMA_V2 | SCHEMA_V3) => return Ok((db.path.clone(), Upgrade::AlreadyCurrent(version))),
        1 => {}
        other => {
            return Err(AppError::UnsupportedSchema(format!(
                "{}: unsupported checkpoint version {other}",
                db.path.display()
            )));
        }
    }

    let backup = if no_backup {
        None
    } else {
        Some(vacuum_into(&db.conn, &db.path)?)
    };

    let tx = db.conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let version = user_version(&tx)?;
    if version != 1 {
        return Err(AppError::Conflict(format!(
            "{}: schema version is now {version}; another process changed it, rerun `impy info`",
            db.path.display()
        )));
    }
    tx.execute_batch(V2_DDL)?;
    let workflows = backfill(&tx)?;
    tx.pragma_update(None, "user_version", SCHEMA_V2)?;
    tx.commit()?;
    set_wal(&db.conn);
    Ok((
        db.path.clone(),
        Upgrade::Upgraded { workflows, backup },
    ))
}

/// A consistent copy at a new, private, absolute path.
fn vacuum_into(conn: &Connection, source: &Path) -> Result<PathBuf, AppError> {
    let now = OffsetDateTime::now_utc();
    let directory = source
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."));
    let stem = source
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_else(|| "workflow".to_string());
    let stamp = format!(
        "{}{:02}{:02}-{:02}{:02}{:02}",
        now.year(),
        now.month() as u8,
        now.day() as u8,
        now.hour() as u8,
        now.minute() as u8,
        now.second() as u8
    );
    let mut suffix = 0;
    let target = loop {
        let name = if suffix == 0 {
            format!("{stem}.v1-backup-{stamp}.sqlite3")
        } else {
            format!("{stem}.v1-backup-{stamp}-{suffix}.sqlite3")
        };
        let target = directory.join(name);
        match private_file(&target, true) {
            Ok(()) => break target,
            Err(error) if error.kind() == ErrorKind::AlreadyExists => suffix += 1,
            Err(error) => return Err(error.into()),
        }
    };
    let text = target.to_string_lossy().into_owned();
    if let Err(error) = conn.execute("VACUUM INTO ?1", [text]) {
        let _ = fs::remove_file(&target);
        return Err(error.into());
    }
    Ok(target)
}

/// One revision per existing workflow, built from the snapshot tables. Text is
/// copied verbatim, so legacy data that v2 would reject is still preserved.
fn backfill(conn: &Connection) -> Result<usize, AppError> {
    let ids = workflow_ids(conn)?;
    for id in &ids {
        let Some(document) = read_snapshot(conn, id)? else {
            continue;
        };
        conn.execute(
            "INSERT INTO workflow_revision(workflow_id, revision, skill_version, saved_at, document, search_text, change)
             VALUES (?1, 1, NULL, ?2, ?3, ?4, ?5)",
            params![
                id,
                document.updated_at,
                model::canonical(&document).map_err(invalid)?,
                model::search_text(&document),
                IMPORT_CHANGE
            ],
        )?;
        let delta = model::diff(None, &document);
        insert_transitions(conn, id, 1, &document.updated_at, &delta.transitions)?;
    }
    Ok(ids.len())
}

fn workflow_ids(conn: &Connection) -> Result<Vec<String>, AppError> {
    let mut statement = conn.prepare("SELECT workflow_id FROM workflow ORDER BY rowid")?;
    let ids = statement
        .query_map([], |row| row.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<String>>>()?;
    Ok(ids)
}

fn bad_status(error: String) -> AppError {
    AppError::Io(format!("stored status is not recognized: {error}"))
}

fn invalid(error: String) -> AppError {
    AppError::Validation(error)
}

/// The current checkpoint from the four snapshot tables, or None.
pub fn read_snapshot(conn: &Connection, id: &str) -> Result<Option<Document>, AppError> {
    let row = conn
        .query_row(
            "SELECT goal, workspace, status, created_at, updated_at, next_action
             FROM workflow WHERE workflow_id=?1",
            [id],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, String>(4)?,
                    row.get::<_, Option<String>>(5)?,
                ))
            },
        )
        .optional()?;
    let Some((goal, workspace, status, created_at, updated_at, next_action)) = row else {
        return Ok(None);
    };

    let baseline = {
        let mut statement =
            conn.prepare("SELECT value FROM baseline WHERE workflow_id=?1 ORDER BY position")?;
        statement
            .query_map([id], |row| row.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<String>>>()?
    };
    let constraints = {
        let mut statement = conn
            .prepare("SELECT value FROM constraint_item WHERE workflow_id=?1 ORDER BY position")?;
        statement
            .query_map([id], |row| row.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<String>>>()?
    };
    let todos = {
        let deps = if user_version(conn)? == SCHEMA_V3 { "depends_on" } else { "'[]'" };
        let mut statement = conn.prepare(&format!(
            "SELECT id, action, status, acceptance, updated_at, note, {deps}
             FROM todo WHERE workflow_id=?1 ORDER BY position"
        ))?;
        statement
            .query_map([id], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, String>(4)?,
                    row.get::<_, Option<String>>(5)?,
                    row.get::<_, String>(6)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?
    };
    let todos = todos
        .into_iter()
        .map(|(id, action, status, acceptance, updated_at, note, deps)| {
            Ok(model::Todo {
                id,
                depends_on: serde_json::from_str(&deps)
                    .map_err(|e| AppError::Io(format!("invalid stored dependencies: {e}")))?,
                action,
                status: status.parse().map_err(bad_status)?,
                acceptance,
                updated_at,
                note,
            })
        })
        .collect::<Result<Vec<_>, AppError>>()?;
    let status = WorkflowStatus::from_str(&status).map_err(bad_status)?;

    Ok(Some(Document {
        workflow_id: id.to_string(),
        goal,
        workspace,
        status,
        created_at,
        updated_at,
        baseline,
        constraints,
        next_action,
        todos,
    }))
}

pub struct SaveOutcome {
    pub revision: i64,
    pub saved_at: String,
    pub change: String,
}

/// Appends revision N+1 and replaces the snapshot, in one IMMEDIATE transaction.
/// Callers validate first. With `expect_revision`, the write is refused unless
/// the stored revision matches (0 means the workflow must not exist yet).
pub fn save(
    conn: &mut Connection,
    document: &Document,
    expect_revision: Option<i64>,
    workspace_was_relative: bool,
) -> Result<SaveOutcome, AppError> {
    let id = document.workflow_id.as_str();
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let current = current_revision(&tx, id)?;
    if let Some(expected) = expect_revision {
        check_revision(id, current, expected)?;
    }
    let previous = match current {
        Some(revision) => Some(verified_snapshot(&tx, id, revision)?.0),
        None => None,
    };
    if workspace_was_relative
        && previous.as_ref().is_some_and(|old| {
            let recorded = Path::new(&old.workspace);
            recorded.is_relative() || resolve(recorded) != Path::new(&document.workspace)
        })
    {
        return Err(invalid("workflow.workspace: use an absolute path to bind an existing checkpoint to a different or previously unknown workspace".to_string()));
    }
    let outcome = write_revision(
        &tx,
        document,
        previous.as_ref(),
        current.unwrap_or(0) + 1,
        OffsetDateTime::now_utc(),
    )?;
    tx.commit()?;
    Ok(outcome)
}

fn current_revision(conn: &Connection, id: &str) -> Result<Option<i64>, AppError> {
    Ok(conn
        .query_row(
            "SELECT revision FROM workflow WHERE workflow_id=?1",
            [id],
            |row| row.get(0),
        )
        .optional()?)
}

fn check_revision(id: &str, current: Option<i64>, expected: i64) -> Result<(), AppError> {
    if current.unwrap_or(0) == expected {
        return Ok(());
    }
    let state = match current {
        Some(revision) => format!("is at revision {revision}"),
        None => "does not exist".to_string(),
    };
    Err(AppError::Conflict(format!(
        "checkpoint {id} {state}, expected revision {expected}; run `impy show {id}` and reapply the change"
    )))
}

pub fn patch(
    conn: &mut Connection,
    id: &str,
    expected: i64,
    operations: &[model::Op],
) -> Result<(SaveOutcome, model::Report), AppError> {
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let now = OffsetDateTime::now_utc();
    let (previous, _, revision) = validate_stored(&tx, id, now)?;
    check_revision(id, Some(revision), expected)?;
    let document = model::apply_ops(&previous, operations, now).map_err(|error| match error {
        model::PatchError::NotFound(message) => AppError::NotFound(message),
        model::PatchError::Invalid(message) => AppError::Validation(message),
    })?;
    let report = model::validate(&document, model::Strictness::Strict, now).map_err(invalid)?;
    let outcome = write_revision(&tx, &document, Some(&previous), revision + 1, now)?;
    tx.commit()?;
    Ok((outcome, report))
}

fn write_revision(
    tx: &rusqlite::Transaction<'_>,
    document: &Document,
    previous: Option<&Document>,
    revision: i64,
    now: OffsetDateTime,
) -> Result<SaveOutcome, AppError> {
    let id = document.workflow_id.as_str();
    let json = model::canonical(document).map_err(invalid)?;
    let text = model::search_text(document);
    let saved_at = model::stamp(now);
    let delta = model::diff(previous, document);
    // Upgrade atomically with the first edge so old clients cannot silently drop dependencies.
    if document.todos.iter().any(|t| !t.depends_on.is_empty()) && user_version(tx)? == SCHEMA_V2 {
        tx.execute_batch(include_str!("../migrations/0003_dependencies.sql"))?;
        tx.pragma_update(None, "user_version", SCHEMA_V3)?;
    }
    tx.execute("DELETE FROM todo WHERE workflow_id=?1", [id])?;
    tx.execute("DELETE FROM baseline WHERE workflow_id=?1", [id])?;
    tx.execute("DELETE FROM constraint_item WHERE workflow_id=?1", [id])?;
    // Upsert, never delete: the revision history references this row.
    tx.execute(
        "INSERT INTO workflow(workflow_id, goal, workspace, status, created_at, updated_at, next_action, skill, revision)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'dao', ?8)
         ON CONFLICT(workflow_id) DO UPDATE SET
            goal=excluded.goal, workspace=excluded.workspace, status=excluded.status,
            created_at=excluded.created_at, updated_at=excluded.updated_at,
            next_action=excluded.next_action, revision=excluded.revision",
        params![
            id,
            document.goal,
            document.workspace,
            document.status.as_str(),
            document.created_at,
            document.updated_at,
            document.next_action,
            revision
        ],
    )?;
    for (position, value) in document.baseline.iter().enumerate() {
        tx.execute(
            "INSERT INTO baseline(workflow_id, position, value) VALUES (?1, ?2, ?3)",
            params![id, position as i64, value],
        )?;
    }
    for (position, value) in document.constraints.iter().enumerate() {
        tx.execute(
            "INSERT INTO constraint_item(workflow_id, position, value) VALUES (?1, ?2, ?3)",
            params![id, position as i64, value],
        )?;
    }
    for (position, todo) in document.todos.iter().enumerate() {
        tx.execute(
            "INSERT INTO todo(workflow_id, position, id, action, status, acceptance, updated_at, note)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                id,
                position as i64,
                todo.id,
                todo.action,
                todo.status.as_str(),
                todo.acceptance,
                todo.updated_at,
                todo.note
            ],
        )?;
        if !todo.depends_on.is_empty() {
            tx.execute(
                "UPDATE todo SET depends_on=?3 WHERE workflow_id=?1 AND position=?2",
                params![id, position as i64, serde_json::to_string(&todo.depends_on).map_err(|e| invalid(e.to_string()))?],
            )?;
        }
    }
    tx.execute(
        "INSERT INTO workflow_revision(workflow_id, revision, skill_version, saved_at, document, search_text, change)
         VALUES (?1, ?2, NULL, ?3, ?4, ?5, ?6)",
        params![id, revision, saved_at, json, text, delta.change],
    )?;
    insert_transitions(tx, id, revision, &saved_at, &delta.transitions)?;
    Ok(SaveOutcome {
        revision,
        saved_at,
        change: delta.change,
    })
}

fn insert_transitions(
    conn: &Connection,
    id: &str,
    revision: i64,
    at: &str,
    transitions: &[Transition],
) -> Result<(), AppError> {
    for transition in transitions {
        conn.execute(
            "INSERT INTO todo_transition(workflow_id, revision, todo_id, from_status, to_status, at, note)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                id,
                revision,
                transition.todo_id,
                transition.from_status.map(|status| status.as_str()),
                transition.to.as_str(),
                at,
                transition.note
            ],
        )?;
    }
    Ok(())
}

pub struct RevisionMeta {
    pub revision: i64,
    pub saved_at: String,
    pub skill_version: Option<String>,
    pub change: Option<String>,
}

fn revision_meta(row: &rusqlite::Row<'_>) -> rusqlite::Result<RevisionMeta> {
    Ok(RevisionMeta {
        revision: row.get(0)?,
        saved_at: row.get(1)?,
        skill_version: row.get(2)?,
        change: row.get(3)?,
    })
}

const REVISION_COLUMNS: &str = "revision, saved_at, skill_version, change";

/// Every revision of a workflow, oldest first. None when the workflow is unknown.
pub fn history(conn: &Connection, id: &str) -> Result<Option<Vec<RevisionMeta>>, AppError> {
    let known: Option<i64> = conn
        .query_row(
            "SELECT revision FROM workflow WHERE workflow_id=?1",
            [id],
            |row| row.get(0),
        )
        .optional()?;
    if known.is_none() {
        return Ok(None);
    }
    let mut statement = conn.prepare(&format!(
        "SELECT {REVISION_COLUMNS} FROM workflow_revision WHERE workflow_id=?1 ORDER BY revision"
    ))?;
    let rows = statement
        .query_map([id], revision_meta)?
        .collect::<rusqlite::Result<Vec<RevisionMeta>>>()?;
    Ok(Some(rows))
}

/// One stored revision and its document. None when workflow or revision is unknown.
pub fn revision_document(
    conn: &Connection,
    id: &str,
    revision: i64,
) -> Result<Option<(RevisionMeta, String)>, AppError> {
    let row = conn
        .query_row(
            &format!(
                "SELECT {REVISION_COLUMNS}, document FROM workflow_revision WHERE workflow_id=?1 AND revision=?2"
            ),
            params![id, revision],
            |row| Ok((revision_meta(row)?, row.get::<_, String>(4)?)),
        )
        .optional()?;
    Ok(row)
}

/// The newest revision of a workflow: its metadata and document text.
pub fn latest_revision(conn: &Connection, id: &str) -> Result<Option<(RevisionMeta, String)>, AppError> {
    let row = conn
        .query_row(
            &format!(
                "SELECT {REVISION_COLUMNS}, document FROM workflow_revision WHERE workflow_id=?1
                 ORDER BY revision DESC LIMIT 1"
            ),
            [id],
            |row| Ok((revision_meta(row)?, row.get::<_, String>(4)?)),
        )
        .optional()?;
    Ok(row)
}

/// A full save can correct legacy fields, but cannot build on inconsistent history.
fn verified_snapshot(
    conn: &Connection,
    id: &str,
    revision: i64,
) -> Result<(Document, model::Strictness), AppError> {
    let snapshot = read_snapshot(conn, id)?
        .ok_or_else(|| AppError::NotFound(format!("No workflow {id}")))?;
    let (meta, document) = latest_revision(conn, id)?
        .ok_or_else(|| invalid(format!("workflow {id} has no revision history")))?;
    if revision != meta.revision {
        return Err(invalid(format!(
            "workflow {id} revision {revision} does not match latest revision {}", meta.revision
        )));
    }
    if model::canonical(&snapshot).map_err(invalid)? != document {
        return Err(invalid(format!(
            "snapshot differs from revision {revision}; the database was changed outside this tool"
        )));
    }
    let strictness = if meta.change.as_deref() == Some(IMPORT_CHANGE) {
        model::Strictness::Legacy
    } else {
        model::Strictness::Strict
    };
    Ok((snapshot, strictness))
}

pub fn validate_stored(
    conn: &Connection,
    id: &str,
    now: OffsetDateTime,
) -> Result<(Document, model::Report, i64), AppError> {
    let revision = current_revision(conn, id)?
        .ok_or_else(|| AppError::NotFound(format!("No workflow {id}")))?;
    let (snapshot, strictness) = verified_snapshot(conn, id, revision)?;
    let report = model::validate(&snapshot, strictness, now).map_err(AppError::Validation)?;
    Ok((snapshot, report, revision))
}

/// (workflow_id, workspace text) for every workflow, in the legacy `find` order.
fn workspaces(conn: &Connection) -> Result<Vec<(String, String)>, AppError> {
    let mut statement =
        conn.prepare("SELECT workflow_id, workspace FROM workflow ORDER BY workflow_id")?;
    let rows = statement
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<rusqlite::Result<Vec<(String, String)>>>()?;
    Ok(rows)
}

/// The same result as Python's `Path.resolve()` for existing and missing paths:
/// symlinks are resolved component by component, so `..` applies to the
/// resolved parent rather than to the text.
pub fn resolve(path: &Path) -> PathBuf {
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        match std::env::current_dir() {
            Ok(cwd) => cwd.join(path),
            Err(_) => path.to_path_buf(),
        }
    };
    let mut resolved = PathBuf::new();
    for component in absolute.components() {
        match component {
            Component::Prefix(_) | Component::RootDir => resolved.push(component.as_os_str()),
            Component::CurDir => {}
            Component::ParentDir => {
                resolved.pop();
            }
            Component::Normal(name) => {
                resolved.push(name);
                if let Ok(real) = std::fs::canonicalize(&resolved) {
                    resolved = real;
                }
            }
        }
    }
    resolved
}

/// Ids of workflows whose stored workspace resolves to `workspace`. A workflow
/// that fails validation is reported on stderr and skipped, like the legacy `find`.
pub fn find(conn: &Connection, workspace: &Path, now: OffsetDateTime) -> Result<Vec<String>, AppError> {
    let mut matches = Vec::new();
    for id in workspace_ids(conn, workspace)? {
        match validate_stored(conn, &id, now) {
            Ok(_) => matches.push(id),
            Err(error) => eprintln!("Invalid checkpoint {id}: {}", error.message()),
        }
    }
    Ok(matches)
}

/// Legacy relative workspace strings have no trustworthy origin. They remain
/// accessible by id, but cannot match a workspace until explicitly rebound.
pub fn workspace_ids(conn: &Connection, workspace: &Path) -> Result<Vec<String>, AppError> {
    let root = resolve(workspace);
    Ok(workspaces(conn)?
        .into_iter()
        .filter(|(_, stored)| {
            let stored = Path::new(stored);
            stored.is_absolute() && resolve(stored) == root
        })
        .map(|(id, _)| id)
        .collect())
}

pub struct SearchFilters<'a> {
    /// When set, only these workflows are searched.
    pub workflow_ids: Option<&'a [String]>,
    pub status: Option<WorkflowStatus>,
    /// Only revisions saved at or after this instant.
    pub since: Option<OffsetDateTime>,
    pub limit: usize,
}

pub struct Hit {
    pub workflow_id: String,
    pub revision: i64,
    pub saved_at: String,
    pub status: WorkflowStatus,
    pub goal: String,
    /// bm25 rank from FTS5 (lower is better); 0.0 for LIKE fallback hits.
    pub rank: f64,
    pub snippet: String,
}

fn placeholders(count: usize) -> String {
    vec!["?"; count].join(", ")
}

fn like_pattern(needle: &str) -> String {
    let mut pattern = String::from("%");
    for character in needle.chars() {
        if matches!(character, '%' | '_' | '\\') {
            pattern.push('\\');
        }
        pattern.push(character);
    }
    pattern.push('%');
    pattern
}

/// Every row that matches, before any grouping.
struct Match {
    workflow_id: String,
    seq: i64,
    saved_at: String,
    rank: f64,
}

/// Runs the query and returns one row per matching revision.
fn matching_revisions(
    conn: &Connection,
    query: &str,
    status: Option<WorkflowStatus>,
    workflow_ids: Option<&[String]>,
) -> Result<Vec<Match>, AppError> {
    let needle = query.trim();
    if needle.is_empty() {
        return Err(AppError::Usage("search query is empty".to_string()));
    }
    // A double quote has no escaped form inside an FTS5 phrase, so such a
    // query takes the literal LIKE path instead.
    let indexed = needle.chars().count() >= MIN_MATCH_CHARS && !needle.contains('"');
    let (matcher, pattern, rank) = if indexed {
        (
            "workflow_revision_fts MATCH ?",
            format!("\"{}\"", needle.replace('"', "\"\"\"")),
            "f.rank",
        )
    } else {
        ("f.search_text LIKE ? ESCAPE '\\'", like_pattern(needle), "0.0")
    };
    let mut sql = format!(
        "SELECT r.workflow_id, r.seq, r.saved_at, {rank}
         FROM workflow_revision_fts f
         JOIN workflow_revision r ON r.seq = f.rowid
         JOIN workflow w ON w.workflow_id = r.workflow_id
         WHERE {matcher}"
    );
    let mut values: Vec<rusqlite::types::Value> = vec![pattern.into()];
    if let Some(status) = status {
        sql.push_str(" AND w.status = ?");
        values.push(status.as_str().to_owned().into());
    }
    if let Some(ids) = workflow_ids {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        sql.push_str(&format!(" AND r.workflow_id IN ({})", placeholders(ids.len())));
        values.extend(ids.iter().map(|id| id.clone().into()));
    }
    let mut statement = conn.prepare(&sql)?;
    let rows = statement
        .query_map(params_from_iter(values), |row| {
            Ok(Match {
                workflow_id: row.get(0)?,
                seq: row.get(1)?,
                saved_at: row.get(2)?,
                rank: row.get(3)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<Match>>>()?;
    Ok(rows)
}

/// Keeps, per workflow, the newest matching revision and its best rank.
/// `since` is compared as a parsed instant, never as text: legacy timestamps
/// such as `+0800` are invisible to SQLite's date functions.
fn newest_matches(matches: Vec<Match>, since: Option<OffsetDateTime>) -> Vec<Match> {
    let mut best: HashMap<String, Match> = HashMap::new();
    for matched in matches {
        if let Some(since) = since {
            match model::parse_timestamp(&matched.saved_at) {
                Ok(instant) if instant >= since => {}
                Ok(_) => continue,
                Err(_) => {
                    eprintln!(
                        "impy: warning: {} has a revision saved at `{}`, which is not a recognizable timestamp; it is left out of --since",
                        matched.workflow_id, matched.saved_at
                    );
                    continue;
                }
            }
        }
        let keep = match best.get(&matched.workflow_id) {
            None => true,
            Some(current) => matched.seq > current.seq,
        };
        if keep {
            best.insert(matched.workflow_id.clone(), matched);
        }
    }
    best.into_iter().map(|(_, matched)| matched).collect()
}

/// Full-text search over every revision. Three or more characters use a quoted
/// FTS5 phrase on the trigram index; shorter queries use LIKE. Each workflow is
/// reported once, at its newest matching revision, best matches first.
pub fn search(conn: &Connection, query: &str, filters: &SearchFilters<'_>) -> Result<Vec<Hit>, AppError> {
    if filters.limit == 0 {
        return Err(AppError::Usage("--limit must be at least 1".to_string()));
    }
    let matches = matching_revisions(conn, query, filters.status, filters.workflow_ids)?;
    let mut matches = newest_matches(matches, filters.since);
    // bm25 ranks are lower for better matches; ties go to the newer revision.
    matches.sort_by(|a, b| {
        a.rank
            .partial_cmp(&b.rank)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(b.seq.cmp(&a.seq))
    });
    matches.truncate(filters.limit);
    if matches.is_empty() {
        return Ok(Vec::new());
    }

    let seqs: Vec<i64> = matches.iter().map(|matched| matched.seq).collect();
    let mut details: HashMap<i64, (String, i64, String, String, String, String)> = {
        let mut statement = conn.prepare(&format!(
            "SELECT r.seq, r.workflow_id, r.revision, r.saved_at, w.status, w.goal, r.search_text
             FROM workflow_revision r JOIN workflow w ON w.workflow_id = r.workflow_id
             WHERE r.seq IN ({})",
            placeholders(seqs.len())
        ))?;
        let rows = statement
            .query_map(params_from_iter(seqs.iter()), |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    (
                        row.get(1)?,
                        row.get(2)?,
                        row.get(3)?,
                        row.get(4)?,
                        row.get(5)?,
                        row.get(6)?,
                    ),
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        rows.into_iter().collect()
    };

    let needle = query.trim();
    let mut hits = Vec::with_capacity(matches.len());
    for matched in matches {
        let (workflow_id, revision, saved_at, status, goal, text) = details
            .remove(&matched.seq)
            .ok_or_else(|| AppError::Io(format!("revision {} vanished during search", matched.seq)))?;
        hits.push(Hit {
            workflow_id,
            revision,
            saved_at,
            status: status.parse().map_err(bad_status)?,
            goal,
            rank: matched.rank,
            snippet: window(&text, needle, 40),
        });
    }
    Ok(hits)
}

fn find_ignore_case(haystack: &[char], needle: &[char]) -> Option<usize> {
    if needle.is_empty() || needle.len() > haystack.len() {
        return None;
    }
    (0..=haystack.len() - needle.len()).find(|&start| {
        haystack[start..start + needle.len()]
            .iter()
            .zip(needle)
            .all(|(a, b)| a.to_lowercase().eq(b.to_lowercase()))
    })
}

/// `[matched]` text with bounded context on each side, on one line.
pub fn window(text: &str, needle: &str, context: usize) -> String {
    let haystack: Vec<char> = text.chars().collect();
    let needle: Vec<char> = needle.chars().collect();
    let found = find_ignore_case(&haystack, &needle);
    let start = found.unwrap_or(0);
    let end = start + if found.is_some() { needle.len() } else { 0 };
    let from = start.saturating_sub(context);
    let to = match found {
        Some(_) => (end + context).min(haystack.len()),
        None => (2 * context).min(haystack.len()),
    };
    let mut out = String::new();
    if from > 0 {
        out.push('…');
    }
    for character in &haystack[from..start] {
        out.push(if *character == '\n' { ' ' } else { *character });
    }
    if found.is_some() {
        out.push('[');
        for character in &haystack[start..end] {
            out.push(*character);
        }
        out.push(']');
    }
    for character in &haystack[end..to] {
        out.push(if *character == '\n' { ' ' } else { *character });
    }
    if to < haystack.len() {
        out.push('…');
    }
    out
}

pub struct ReindexOutcome {
    pub revisions: usize,
    pub transitions: usize,
}

/// Rebuilds the FTS index and the todo transitions from the stored revisions.
/// Both are derived data; the revisions are the source of truth. A revision's
/// transitions can only be derived from its immediate predecessor, so rows whose
/// predecessor (or own revision) was removed by `prune` are left untouched.
pub fn reindex(conn: &mut Connection) -> Result<ReindexOutcome, AppError> {
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    tx.execute_batch(
        "DELETE FROM todo_transition
         WHERE EXISTS (
             SELECT 1 FROM workflow_revision current
             WHERE current.workflow_id = todo_transition.workflow_id
               AND current.revision = todo_transition.revision
               AND (current.revision = 1 OR EXISTS (
                     SELECT 1 FROM workflow_revision previous
                     WHERE previous.workflow_id = current.workflow_id
                       AND previous.revision = current.revision - 1)));
         INSERT INTO workflow_revision_fts(workflow_revision_fts) VALUES ('rebuild');",
    )?;
    let ids = workflow_ids(&tx)?;
    let mut revisions = 0;
    let mut transitions = 0;
    for id in &ids {
        let rows: Vec<(i64, String, String)> = {
            let mut statement = tx.prepare(
                "SELECT revision, saved_at, document FROM workflow_revision WHERE workflow_id=?1
                 ORDER BY revision",
            )?;
            statement
                .query_map([id], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
                .collect::<rusqlite::Result<Vec<_>>>()?
        };
        let mut previous: Option<(i64, Document)> = None;
        for (revision, saved_at, document) in rows {
            let next = model::parse_document(&document).map_err(|error| {
                AppError::Validation(format!("revision {id}#{revision} does not parse: {error}"))
            })?;
            let predecessor = match &previous {
                Some((earlier, document)) if earlier + 1 == revision => Some(document),
                _ => None,
            };
            if revision == 1 || predecessor.is_some() {
                let delta = model::diff(predecessor, &next);
                insert_transitions(&tx, id, revision, &saved_at, &delta.transitions)?;
                transitions += delta.transitions.len();
            }
            revisions += 1;
            previous = Some((revision, next));
        }
    }
    tx.commit()?;
    Ok(ReindexOutcome {
        revisions,
        transitions,
    })
}

/// Deletes old revisions of finished workflows. With `keep_last`, all but the
/// newest N go; with `older_than`, only revisions saved before that window do;
/// with both, a revision must satisfy both. The newest revision of a workflow is
/// never deleted, and neither is a revision whose timestamp cannot be read.
/// Transitions are kept: they are the compact history. The file does not shrink
/// until VACUUM.
pub fn prune(
    conn: &mut Connection,
    keep_last: Option<i64>,
    older_than: Option<time::Duration>,
    now: OffsetDateTime,
) -> Result<usize, AppError> {
    if keep_last.is_none() && older_than.is_none() {
        return Err(AppError::Usage(
            "prune needs --keep-last or --older-than, or both".to_string(),
        ));
    }
    let keep = keep_last.unwrap_or(1);
    if keep < 1 {
        return Err(AppError::Usage("--keep-last must be at least 1".to_string()));
    }
    if let Some(window) = older_than {
        if window.is_zero() || window.is_negative() {
            return Err(AppError::Usage("--older-than must be positive".to_string()));
        }
    }

    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let candidates: Vec<(i64, String)> = {
        let mut statement = tx.prepare(
            "SELECT seq, saved_at FROM workflow_revision
             WHERE workflow_id IN (SELECT workflow_id FROM workflow WHERE status IN ('completed', 'cancelled'))
               AND revision <= (SELECT MAX(r.revision) FROM workflow_revision r
                                WHERE r.workflow_id = workflow_revision.workflow_id) - ?1",
        )?;
        statement
            .query_map([keep], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?
    };
    let doomed: Vec<i64> = match older_than {
        None => candidates.into_iter().map(|(seq, _)| seq).collect(),
        Some(window) => {
            let cutoff = now - window;
            candidates
                .into_iter()
                .filter_map(|(seq, saved_at)| match model::parse_timestamp(&saved_at) {
                    Ok(instant) if instant < cutoff => Some(seq),
                    Ok(_) => None,
                    Err(_) => {
                        eprintln!(
                            "impy: warning: a revision saved at `{saved_at}` has no recognizable timestamp; it is kept"
                        );
                        None
                    }
                })
                .collect()
        }
    };
    let mut deleted = 0;
    for chunk in doomed.chunks(500) {
        deleted += tx.execute(
            &format!("DELETE FROM workflow_revision WHERE seq IN ({})", placeholders(chunk.len())),
            params_from_iter(chunk.iter()),
        )?;
    }
    tx.commit()?;
    Ok(deleted)
}

pub struct ListFilters<'a> {
    /// When set, only these workflows are listed.
    pub workflow_ids: Option<&'a [String]>,
    pub status: Option<WorkflowStatus>,
    pub skill: Option<&'a str>,
    /// Only checkpoints whose `updated_at` is at or after this instant.
    pub since: Option<OffsetDateTime>,
}

pub struct Listing {
    pub workflow_id: String,
    pub status: WorkflowStatus,
    pub revision: i64,
    pub updated_at: String,
    pub goal: String,
    pub next_action: Option<String>,
}

/// Checkpoints in order of their most recent save. Time filtering happens here
/// on the parsed instant, not in SQL on text, so `+08:00` and `Z` compare
/// correctly. Returns the rows and how many `limit` left out.
pub fn list(conn: &Connection, filters: &ListFilters<'_>, limit: usize) -> Result<(Vec<Listing>, usize), AppError> {
    if limit == 0 {
        return Err(AppError::Usage("--limit must be at least 1".to_string()));
    }
    if matches!(filters.workflow_ids, Some(ids) if ids.is_empty()) {
        return Ok((Vec::new(), 0));
    }
    let mut sql = String::from(
        "SELECT w.workflow_id, w.status, w.revision, w.updated_at, w.goal, w.next_action,
                (SELECT MAX(r.seq) FROM workflow_revision r WHERE r.workflow_id = w.workflow_id)
         FROM workflow w WHERE 1 = 1",
    );
    let mut values: Vec<rusqlite::types::Value> = Vec::new();
    if let Some(status) = filters.status {
        sql.push_str(" AND w.status = ?");
        values.push(status.as_str().to_owned().into());
    }
    if let Some(skill) = filters.skill {
        sql.push_str(" AND w.skill = ?");
        values.push(skill.to_owned().into());
    }
    if let Some(ids) = filters.workflow_ids {
        sql.push_str(&format!(" AND w.workflow_id IN ({})", placeholders(ids.len())));
        values.extend(ids.iter().map(|id| id.clone().into()));
    }
    sql.push_str(" ORDER BY 7 DESC");
    let rows: Vec<(String, String, i64, String, String, Option<String>)> = {
        let mut statement = conn.prepare(&sql)?;
        statement
            .query_map(params_from_iter(values), |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, i64>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, String>(4)?,
                    row.get::<_, Option<String>>(5)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?
    };
    let mut rows: Vec<Listing> = rows
        .into_iter()
        .map(|(workflow_id, status, revision, updated_at, goal, next_action)| {
            Ok(Listing {
                status: status.parse().map_err(bad_status)?,
                workflow_id,
                revision,
                updated_at,
                goal,
                next_action,
            })
        })
        .collect::<Result<Vec<_>, AppError>>()?;
    if let Some(since) = filters.since {
        let mut kept = Vec::with_capacity(rows.len());
        for row in rows {
            match model::parse_timestamp(&row.updated_at) {
                Ok(instant) if instant >= since => kept.push(row),
                Ok(_) => {}
                Err(_) => eprintln!(
                    "impy: warning: {} has updated_at `{}`, which is not a recognizable timestamp; it is left out of --since",
                    row.workflow_id, row.updated_at
                ),
            }
        }
        rows = kept;
    }
    let omitted = rows.len().saturating_sub(limit);
    rows.truncate(limit);
    Ok((rows, omitted))
}

/// Row counts for `info`. Only tables this build knows are counted, so an
/// unknown future schema still reports its version instead of failing.
pub fn counts(conn: &Connection, version: i64) -> Result<(Option<i64>, Option<i64>, Option<i64>), AppError> {
    if !matches!(version, 1 | SCHEMA_V2 | SCHEMA_V3) {
        return Ok((None, None, None));
    }
    let workflows = Some(conn.query_row("SELECT count(*) FROM workflow", [], |row| row.get::<_, i64>(0))?);
    let mut revisions = None;
    let mut transitions = None;
    if matches!(version, SCHEMA_V2 | SCHEMA_V3) {
        revisions = Some(conn.query_row(
            "SELECT count(*) FROM workflow_revision",
            [],
            |row| row.get(0),
        )?);
        transitions = Some(conn.query_row(
            "SELECT count(*) FROM todo_transition",
            [],
            |row| row.get(0),
        )?);
    }
    Ok((workflows, revisions, transitions))
}

pub fn schema_version(conn: &Connection) -> Result<i64, AppError> {
    user_version(conn)
}

pub fn mode(conn: &Connection) -> Result<String, AppError> {
    journal_mode(conn)
}

pub fn sqlite_version(conn: &Connection) -> Result<String, AppError> {
    Ok(conn.query_row("SELECT sqlite_version()", [], |row| row.get(0))?)
}
