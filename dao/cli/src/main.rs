//! `impy`: the Dao skill's checkpoint store.
//!
//! Checkpoints live in <skill-root>/state/workflow.sqlite3 (schema v2/v3). Every
//! save appends a complete revision, todo status changes are recorded as
//! transitions, and the text of every revision is indexed for `search`.
//!
//! Exit codes: 0 success · 1 invalid input · 2 not found · 3 revision conflict ·
//! 4 unsupported schema · 5 I/O.

mod error;
mod guide;
mod model;
mod store;

use clap::{Parser, Subcommand, ValueEnum};
use error::AppError;
use model::{TodoStatus, WorkflowStatus};
use serde_json::json;
use std::collections::HashSet;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use time::OffsetDateTime;

#[derive(Clone, Copy, PartialEq, Eq, ValueEnum)]
enum Format {
    Text,
    Json,
}

/// Validate, find, save and retrieve workflow checkpoints.
#[derive(Parser)]
#[command(
    name = "impy",
    version,
    about,
    propagate_version = true,
    after_help = "Exit codes: 0 ok · 1 invalid input or usage · 2 not found · 3 revision conflict · 4 unsupported schema · 5 I/O or database failure.\nRun `impy guide` for the checkpoint document, patch operations and validator rules."
)]
struct Cli {
    #[command(subcommand)]
    command: Command,

    /// Machine-readable output
    #[arg(long, value_enum, global = true, default_value_t = Format::Text)]
    format: Format,
}

#[derive(Subcommand)]
enum Command {
    /// Check a stored checkpoint, or a document given with --doc [FILE]
    Validate {
        /// Workflow id of the stored checkpoint
        workflow_id: Option<String>,
        /// Check this document instead; "-" or no value reads stdin
        #[arg(long, num_args = 0..=1, default_missing_value = "-", conflicts_with = "workflow_id")]
        doc: Option<String>,
    },
    /// Print the checkpoint document, patch operations and validator rules
    Guide,
    /// Print the ids of checkpoints whose workspace resolves to WORKSPACE
    Find { workspace: PathBuf },
    /// List ready, waiting, externally blocked and running tasks without changing them
    Ready { workflow_id: String },
    /// Print a checkpoint as the canonical JSON document
    Show {
        workflow_id: String,
        /// Print this revision instead of the current checkpoint
        #[arg(long)]
        revision: Option<i64>,
    },
    /// Validate a document and replace the checkpoint, appending a revision
    Save {
        /// Document to save; omitted or "-" reads stdin
        document: Option<String>,
        /// Refuse unless the checkpoint is at this revision (0: must not exist)
        #[arg(long)]
        expect_revision: Option<i64>,
    },
    /// Import a legacy JSON document; same as save
    Migrate { file: PathBuf },
    /// Bring a v1 checkpoint database to schema v2
    UpgradeDb {
        /// Skip the consistent backup copy written before migrating
        #[arg(long)]
        no_backup: bool,
    },
    /// List the revisions of a checkpoint
    History {
        workflow_id: String,
        /// Print this revision's document instead of the list
        #[arg(long)]
        revision: Option<i64>,
    },
    /// Change a stored checkpoint with a list of operations, appending a revision
    Patch {
        workflow_id: String,
        /// JSON array of operations; "@FILE" reads a file, "-" reads stdin
        #[arg(long)]
        ops: String,
        /// Refuse unless the checkpoint is at this revision
        #[arg(long)]
        expect_revision: i64,
    },
    /// List checkpoints, most recently saved first
    List {
        /// Only checkpoints whose workspace resolves to this path
        #[arg(long)]
        workspace: Option<PathBuf>,
        /// Only checkpoints currently in this status
        #[arg(long, value_enum)]
        status: Option<WorkflowStatus>,
        /// Only checkpoints kept by this skill
        #[arg(long)]
        skill: Option<String>,
        /// Only checkpoints updated at or after this instant (2026-12-10T00:00:00Z or 2026-12-10)
        #[arg(long)]
        since: Option<String>,
        /// Most checkpoints to print
        #[arg(long, default_value_t = 100)]
        limit: usize,
    },
    /// Full-text search over every revision
    Search {
        query: String,
        /// Only workflows whose workspace resolves to this path
        #[arg(long)]
        workspace: Option<PathBuf>,
        /// Only workflows currently in this status
        #[arg(long, value_enum)]
        status: Option<WorkflowStatus>,
        /// Only revisions saved at or after this instant (2026-12-10T00:00:00Z or 2026-12-10)
        #[arg(long)]
        since: Option<String>,
        /// Most results to print
        #[arg(long, default_value_t = 20)]
        limit: usize,
    },
    /// Rebuild the full-text index and todo transitions from the revisions
    Reindex,
    /// Delete old revisions of finished workflows
    Prune {
        /// Keep the newest N revisions of each finished workflow
        #[arg(long)]
        keep_last: Option<i64>,
        /// Only revisions saved longer ago than this (for example 30d; units h, d, w)
        #[arg(long)]
        older_than: Option<String>,
    },
    /// Show the database location, schema version, journal mode and counts
    Info,
}

fn main() -> ExitCode {
    let cli = match Cli::try_parse() {
        Ok(cli) => cli,
        Err(error) => {
            let ok = matches!(
                error.kind(),
                clap::error::ErrorKind::DisplayHelp | clap::error::ErrorKind::DisplayVersion
            );
            let _ = error.print();
            return ExitCode::from(u8::from(!ok));
        }
    };
    match run(&cli) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("impy: {}", error.message());
            ExitCode::from(error.exit_code() as u8)
        }
    }
}

fn invalid(error: String) -> AppError {
    AppError::Validation(error)
}

fn io_error(error: String) -> AppError {
    AppError::Io(error)
}

/// A document from a file, or from stdin for "-".
fn read_document(spec: &str) -> Result<String, AppError> {
    let result = if spec == "-" {
        let mut text = String::new();
        std::io::stdin()
            .read_to_string(&mut text)
            .map(|_| text)
    } else {
        std::fs::read_to_string(spec)
    };
    result.map_err(|error| {
        AppError::Validation(format!("cannot read the workflow document: {error}"))
    })
}

/// Parse, validate and save in the legacy order: an invalid document never
/// creates or touches the database.
fn save_text(text: &str, expect_revision: Option<i64>) -> Result<(PathBuf, String), AppError> {
    if let Some(expected) = expect_revision {
        if expected < 0 {
            return Err(AppError::Usage("--expect-revision cannot be negative".to_string()));
        }
    }
    let mut document = model::parse_document(text).map_err(invalid)?;
    let workspace_was_relative = Path::new(&document.workspace).is_relative();
    if !document.workspace.trim().is_empty() {
        let workspace = Path::new(&document.workspace);
        let absolute = std::path::absolute(workspace)?;
        document.workspace = store::resolve(&absolute)
            .into_os_string()
            .into_string()
            .map_err(|_| invalid("workflow.workspace: resolved path is not UTF-8".to_string()))?;
    }
    let report = model::validate(&document, model::Strictness::Strict, OffsetDateTime::now_utc())
        .map_err(invalid)?;
    for warning in &report.warnings {
        eprintln!("impy: warning: {warning}");
    }
    let workflow_id = document.workflow_id.clone();
    let mut db = store::open_write_v2()?;
    let outcome = store::save(&mut db.conn, &document, expect_revision, workspace_was_relative)?;
    Ok((db.path.clone(), json!({
        "path": db.path,
        "workflow_id": workflow_id,
        "revision": outcome.revision,
        "saved_at": outcome.saved_at,
        "change": outcome.change,
    }).to_string()))
}

/// The operations for `patch --ops`: inline JSON, "@" followed by a file, or "-" for stdin.
fn read_ops(spec: &str) -> Result<String, AppError> {
    if let Some(path) = spec.strip_prefix('@') {
        return std::fs::read_to_string(path)
            .map_err(|error| AppError::Validation(format!("cannot read the operations: {error}")));
    }
    if spec == "-" {
        return read_document(spec);
    }
    Ok(spec.to_string())
}

fn parse_optional_instant(text: Option<&str>) -> Result<Option<OffsetDateTime>, AppError> {
    text.map(model::parse_instant).transpose().map_err(invalid)
}

/// One line of at most `limit` characters, for the text listing.
fn one_line(text: &str, limit: usize) -> String {
    let mut out = String::new();
    for character in text.chars().take(limit) {
        out.push(if character == '\n' { ' ' } else { character });
    }
    if text.chars().count() > limit {
        out.push('…');
    }
    out
}

fn file_bytes(path: &Path) -> Option<u64> {
    std::fs::metadata(path).ok().map(|metadata| metadata.len())
}

fn sidecar(path: &Path, suffix: &str) -> PathBuf {
    PathBuf::from(format!("{}{suffix}", path.display()))
}

fn print_header(meta: &store::RevisionMeta) {
    println!(
        "# revision {}  saved_at {}  change: {}",
        meta.revision,
        meta.saved_at,
        meta.change.as_deref().unwrap_or("-")
    );
}

fn print_ready(document: &model::Document, revision: i64, json: bool) {
    let completed: HashSet<_> = document.todos.iter()
        .filter(|t| t.status == TodoStatus::Completed)
        .map(|t| &t.id)
        .collect();
    let mut ready = Vec::new();
    let mut waiting = Vec::new();
    let mut blocked = Vec::new();
    let mut running = Vec::new();
    if !json {
        println!("{} ({}), revision {revision}", document.workflow_id.escape_debug(), document.status);
    }
    let tasks = if document.status.is_terminal() { &[][..] } else { &document.todos[..] };
    for task in tasks {
        let unmet: Vec<_> = task.depends_on.iter()
            .filter(|id| !completed.contains(id))
            .map(String::as_str)
            .collect();
        let (group, rows) = match task.status {
            TodoStatus::Pending if unmet.is_empty() => ("ready", &mut ready),
            TodoStatus::Pending => ("waiting", &mut waiting),
            TodoStatus::Blocked => ("blocked", &mut blocked),
            TodoStatus::Running => ("running", &mut running),
            TodoStatus::Completed | TodoStatus::Skipped => continue,
        };
        if json {
            rows.push(json!({
                "id": task.id, "action": task.action, "waiting_for": unmet, "note": task.note
            }));
        } else {
            print!("{group}\t{}\t{}", task.id.escape_debug(), task.action.escape_debug());
            if !unmet.is_empty() {
                print!(" (waiting for {})", unmet.join(", ").escape_debug());
            }
            if let Some(reason) = task.note.as_ref().filter(|_| task.status == TodoStatus::Blocked) {
                print!(" — {}", reason.escape_debug());
            }
            println!();
        }
    }
    if json {
        println!("{}", json!({
            "workflow_id": document.workflow_id, "revision": revision, "status": document.status,
            "ready": ready, "waiting": waiting, "blocked": blocked, "running": running
        }));
    }
}

fn run(cli: &Cli) -> Result<(), AppError> {
    let json = cli.format == Format::Json;
    match &cli.command {
        Command::Guide => print!("{}", guide::GUIDE),
        Command::Ready { workflow_id } => {
            let db = store::open_read_v2()?
                .ok_or_else(|| AppError::NotFound(format!("No workflow {workflow_id}")))?;
            let tx = db.conn.unchecked_transaction()?;
            let (document, report, revision) = store::validate_stored(&tx, workflow_id, OffsetDateTime::now_utc())?;
            for warning in report.warnings {
                eprintln!("impy: warning: {warning}");
            }
            print_ready(&document, revision, json);
        }
        Command::Validate { workflow_id, doc } => {
            let now = OffsetDateTime::now_utc();
            let (id, revision, report) = match doc {
                Some(spec) => {
                    let document = model::parse_document(&read_document(spec)?).map_err(invalid)?;
                    let report = model::validate(&document, model::Strictness::Strict, now)
                        .map_err(invalid)?;
                    (document.workflow_id, None, report)
                }
                None => {
                    let id = workflow_id.as_deref().ok_or_else(|| {
                        AppError::Usage("validate needs a workflow id or --doc [FILE]".to_string())
                    })?;
                    let db = store::open_read_v2()?
                        .ok_or_else(|| AppError::NotFound(format!("No workflow {id}")))?;
                    let tx = db.conn.unchecked_transaction()?;
                    let (document, report, revision) = store::validate_stored(&tx, id, now)?;
                    (document.workflow_id, Some(revision), report)
                }
            };
            for warning in &report.warnings {
                eprintln!("impy: warning: {warning}");
            }
            if json {
                println!(
                    "{}",
                    json!({"workflow_id": id, "revision": revision, "valid": true, "warnings": report.warnings})
                );
            } else {
                println!("Valid checkpoint");
            }
        }

        Command::Find { workspace } => {
            let ids = match store::open_read_v2()? {
                Some(db) => {
                    let tx = db.conn.unchecked_transaction()?;
                    store::find(&tx, workspace, OffsetDateTime::now_utc())?
                }
                None => Vec::new(),
            };
            if json {
                println!("{}", json!(ids));
            } else {
                for id in ids {
                    println!("{id}");
                }
            }
        }

        Command::Show { workflow_id, revision } => {
            let db = store::open_read_v2()?.ok_or_else(|| match revision {
                Some(revision) => AppError::NotFound(format!("No revision {revision} for workflow {workflow_id}")),
                None => AppError::NotFound(format!("No workflow {workflow_id}")),
            })?;
            let tx = db.conn.unchecked_transaction()?;
            let (meta, text) = match revision {
                Some(revision) => {
                    let (meta, text) = store::revision_document(&tx, workflow_id, *revision)?
                        .ok_or_else(|| {
                            AppError::NotFound(format!(
                                "No revision {revision} for workflow {workflow_id}"
                            ))
                        })?;
                    (Some(meta), text)
                }
                None => {
                    let snapshot = store::read_snapshot(&tx, workflow_id)?
                        .ok_or_else(|| AppError::NotFound(format!("No workflow {workflow_id}")))?;
                    (
                        store::latest_revision(&tx, workflow_id)?.map(|(meta, _)| meta),
                        model::canonical(&snapshot).map_err(io_error)?,
                    )
                }
            };
            let document = model::parse_document(&text).map_err(io_error)?;
            if !json {
                if let Some(meta) = &meta {
                    print_header(meta);
                }
            }
            println!("{}", model::pretty(&document).map_err(io_error)?);
        }

        Command::Save { document, expect_revision } => {
            let text = match document {
                Some(spec) => read_document(spec)?,
                None => read_document("-")?,
            };
            let (path, saved) = save_text(&text, *expect_revision)?;
            if json {
                println!("{saved}");
            } else {
                println!("{}", path.display());
            }
        }

        Command::Patch { workflow_id, expect_revision, ops } => {
            if *expect_revision < 0 {
                return Err(AppError::Usage("--expect-revision cannot be negative".to_string()));
            }
            let operations = model::parse_ops(&read_ops(ops)?).map_err(invalid)?;
            let mut db = store::open_write_v2()?;
            let (outcome, report) = store::patch(&mut db.conn, workflow_id, *expect_revision, &operations)?;
            for warning in &report.warnings {
                eprintln!("impy: warning: {warning}");
            }
            if json {
                println!(
                    "{}",
                    json!({
                        "path": db.path,
                        "workflow_id": workflow_id,
                        "revision": outcome.revision,
                        "saved_at": outcome.saved_at,
                        "change": outcome.change,
                    })
                );
            } else {
                println!("{}", db.path.display());
            }
        }

        Command::List { workspace, status, skill, since, limit } => {
            let since = parse_optional_instant(since.as_deref())?;
            if *limit == 0 {
                return Err(AppError::Usage("--limit must be at least 1".to_string()));
            }
            let (rows, omitted) = if let Some(db) = store::open_read_v2()? {
                let tx = db.conn.unchecked_transaction()?;
                let scoped = workspace
                    .as_deref()
                    .map(|root| store::workspace_ids(&tx, root))
                    .transpose()?;
                store::list(
                    &tx,
                    &store::ListFilters {
                        workflow_ids: scoped.as_deref(),
                        status: *status,
                        skill: skill.as_deref(),
                        since,
                    },
                    *limit,
                )?
            } else {
                (Vec::new(), 0)
            };
            if json {
                let checkpoints: Vec<serde_json::Value> = rows
                    .iter()
                    .map(|row| {
                        json!({
                            "workflow_id": row.workflow_id,
                            "status": row.status.as_str(),
                            "revision": row.revision,
                            "updated_at": row.updated_at,
                            "goal": row.goal,
                            "next_action": row.next_action,
                        })
                    })
                    .collect();
                println!("{}", json!({"checkpoints": checkpoints, "omitted": omitted}));
            } else {
                for row in &rows {
                    println!(
                        "{}  {}  r{}  {}  {}",
                        row.workflow_id,
                        row.status.as_str(),
                        row.revision,
                        row.updated_at,
                        one_line(&row.goal, 100)
                    );
                }
                if omitted > 0 {
                    println!("… {omitted} more; raise --limit to see them");
                }
            }
        }

        Command::Migrate { file } => {
            let text = std::fs::read_to_string(file).map_err(|error| {
                AppError::Validation(format!("cannot read the workflow document: {error}"))
            })?;
            let (path, saved) = save_text(&text, None)?;
            if json {
                println!("{saved}");
            } else {
                println!("{}", path.display());
            }
        }

        Command::UpgradeDb { no_backup } => {
            let (path, outcome) = store::upgrade(*no_backup)?;
            let (kind, version, workflows, backup) = match outcome {
                store::Upgrade::Initialized => ("initialized", store::SCHEMA_V2, Some(0usize), None),
                store::Upgrade::AlreadyCurrent(version) => {
                    let kind = if version == store::SCHEMA_V3 { "already-v3" } else { "already-v2" };
                    (kind, version, None, None)
                }
                store::Upgrade::Upgraded { workflows, backup } => {
                    ("upgraded", store::SCHEMA_V2, Some(workflows), backup)
                }
            };
            let mode = store::open_read()?
                .map(|db| store::mode(&db.conn))
                .transpose()?
                .unwrap_or_default();
            if json {
                println!(
                    "{}",
                    json!({
                        "path": path,
                        "result": kind,
                        "schema_version": version,
                        "workflows": workflows,
                        "backup": backup,
                        "journal_mode": mode,
                    })
                );
            } else {
                println!("path: {}", path.display());
                println!("result: {kind}");
                if let Some(workflows) = workflows {
                    println!("workflows imported: {workflows}");
                }
                match &backup {
                    Some(backup) => println!("backup: {}", backup.display()),
                    None => println!("backup: none"),
                }
                println!("schema_version: {version}");
                println!("journal_mode: {mode}");
            }
        }

        Command::History { workflow_id, revision } => {
            let db = store::open_read_v2()?.ok_or_else(|| match revision {
                Some(revision) => AppError::NotFound(format!("No revision {revision} for workflow {workflow_id}")),
                None => AppError::NotFound(format!("No workflow {workflow_id}")),
            })?;
            let tx = db.conn.unchecked_transaction()?;
            if let Some(revision) = revision {
                let (_, text) = store::revision_document(&tx, workflow_id, *revision)?
                    .ok_or_else(|| {
                        AppError::NotFound(format!("No revision {revision} for workflow {workflow_id}"))
                    })?;
                let document = model::parse_document(&text).map_err(io_error)?;
                println!("{}", model::pretty(&document).map_err(io_error)?);
                return Ok(());
            }
            let revisions = store::history(&tx, workflow_id)?
                .ok_or_else(|| AppError::NotFound(format!("No workflow {workflow_id}")))?;
            if json {
                let rows: Vec<serde_json::Value> = revisions
                    .iter()
                    .map(|meta| {
                        json!({
                            "revision": meta.revision,
                            "saved_at": meta.saved_at,
                            "skill_version": meta.skill_version,
                            "change": meta.change,
                        })
                    })
                    .collect();
                println!("{}", json!(rows));
            } else {
                for meta in &revisions {
                    println!(
                        "{}\t{}\t{}\t{}",
                        meta.revision,
                        meta.saved_at,
                        meta.skill_version.as_deref().unwrap_or("-"),
                        meta.change.as_deref().unwrap_or("-")
                    );
                }
            }
        }

        Command::Search { query, workspace, status, since, limit } => {
            let since = parse_optional_instant(since.as_deref())?;
            if *limit == 0 {
                return Err(AppError::Usage("--limit must be at least 1".to_string()));
            }
            let hits = if let Some(db) = store::open_read_v2()? {
                let tx = db.conn.unchecked_transaction()?;
                let scoped = workspace
                    .as_deref()
                    .map(|root| store::workspace_ids(&tx, root))
                    .transpose()?;
                store::search(
                    &tx,
                    query,
                    &store::SearchFilters {
                        workflow_ids: scoped.as_deref(),
                        status: *status,
                        since,
                        limit: *limit,
                    },
                )?
            } else {
                Vec::new()
            };
            if json {
                let rows: Vec<serde_json::Value> = hits
                    .iter()
                    .map(|hit| {
                        json!({
                            "workflow_id": hit.workflow_id,
                            "revision": hit.revision,
                            "status": hit.status.as_str(),
                            "saved_at": hit.saved_at,
                            "rank": hit.rank,
                            "goal": hit.goal,
                            "snippet": hit.snippet,
                        })
                    })
                    .collect();
                println!("{}", json!(rows));
            } else if hits.is_empty() {
                println!("No matches");
            } else {
                for hit in &hits {
                    println!(
                        "{}  {}  revision {}  rank {:.3}  {}",
                        hit.workflow_id,
                        hit.status.as_str(),
                        hit.revision,
                        hit.rank,
                        hit.saved_at
                    );
                    println!("  {}", hit.snippet);
                }
            }
        }

        Command::Reindex => {
            let mut db = store::open_write_v2()?;
            let outcome = store::reindex(&mut db.conn)?;
            if json {
                println!(
                    "{}",
                    json!({"revisions": outcome.revisions, "transitions": outcome.transitions})
                );
            } else {
                println!(
                    "reindexed {} revision(s), rebuilt {} transition(s)",
                    outcome.revisions, outcome.transitions
                );
            }
        }

        Command::Prune { keep_last, older_than } => {
            let window = match older_than {
                Some(text) => Some(model::parse_window(text).map_err(|message| AppError::Usage(message))?),
                None => None,
            };
            let mut db = store::open_write_v2()?;
            let deleted = store::prune(&mut db.conn, *keep_last, window, OffsetDateTime::now_utc())?;
            if json {
                println!(
                    "{}",
                    json!({"deleted_revisions": deleted, "keep_last": keep_last, "older_than": older_than})
                );
            } else {
                println!("deleted {deleted} revision(s)");
            }
        }

        Command::Info => {
            let info = match store::open_read()? {
                None => json!({"path": store::db_path()?, "exists": false}),
                Some(db) => {
                    let tx = db.conn.unchecked_transaction()?;
                    let version = store::schema_version(&tx)?;
                    let (workflows, revisions, transitions) = store::counts(&tx, version)?;
                    json!({
                        "path": db.path,
                        "exists": true,
                        "schema_version": version,
                        "journal_mode": store::mode(&db.conn)?,
                        "sqlite_version": store::sqlite_version(&db.conn)?,
                        "counts": {
                            "workflows": workflows,
                            "revisions": revisions,
                            "transitions": transitions,
                        },
                        "bytes": {
                            "database": file_bytes(&db.path),
                            "wal": file_bytes(&sidecar(&db.path, "-wal")),
                            "shm": file_bytes(&sidecar(&db.path, "-shm")),
                        },
                    })
                }
            };
            if json {
                println!("{info}");
            } else {
                println!("path: {}", info["path"].as_str().unwrap_or_default());
                println!("exists: {}", info["exists"]);
                for (key, value) in info.as_object().into_iter().flatten() {
                    if matches!(key.as_str(), "path" | "exists") {
                        continue;
                    }
                    if let Some(inner) = value.as_object() {
                        for (name, item) in inner {
                            println!("{key}.{name}: {item}");
                        }
                    } else {
                        println!("{key}: {value}");
                    }
                }
            }
        }
    }
    Ok(())
}
