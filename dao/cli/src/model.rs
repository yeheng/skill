//! The checkpoint document: typed shape, strict parsing, cross-field rules, the
//! flattened text that gets indexed, and the diff between two revisions.

use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fmt;
use std::str::FromStr;
use time::format_description::well_known::Rfc3339;
use time::OffsetDateTime;

/// Whole-document and single-field size limits. The largest note seen in the v1
/// database is 336 bytes, so honest use never comes near them.
pub const DOC_LIMIT_BYTES: usize = 256 * 1024;
pub const FIELD_LIMIT_BYTES: usize = 16 * 1024;
const FUTURE_SLACK: time::Duration = time::Duration::hours(1);
const CHANGE_LIMIT_CHARS: usize = 1024;

/// Field names the documented schema lists as required. A field must be present
/// even when its value is null.
pub const DOC_REQUIRED: [&str; 10] = [
    "workflow_id",
    "goal",
    "workspace",
    "status",
    "created_at",
    "updated_at",
    "baseline",
    "constraints",
    "next_action",
    "todos",
];
pub const TODO_REQUIRED: [&str; 6] = ["id", "action", "status", "acceptance", "updated_at", "note"];

macro_rules! status_enum {
    ($name:ident { $($variant:ident => $text:literal),+ $(,)? }) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, clap::ValueEnum)]
        #[serde(rename_all = "lowercase")]
        pub enum $name {
            $($variant),+
        }

        impl $name {
            pub fn as_str(self) -> &'static str {
                match self {
                    $(Self::$variant => $text),+
                }
            }
        }

        impl FromStr for $name {
            type Err = String;

            fn from_str(text: &str) -> Result<Self, Self::Err> {
                match text {
                    $($text => Ok(Self::$variant),)+
                    other => Err(format!("invalid status `{other}`")),
                }
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(self.as_str())
            }
        }
    };
}

status_enum!(WorkflowStatus {
    Running => "running",
    Blocked => "blocked",
    Interrupted => "interrupted",
    Completed => "completed",
    Cancelled => "cancelled",
});

status_enum!(TodoStatus {
    Pending => "pending",
    Running => "running",
    Completed => "completed",
    Blocked => "blocked",
    Skipped => "skipped",
});

impl WorkflowStatus {
    pub fn is_terminal(self) -> bool {
        matches!(self, WorkflowStatus::Completed | WorkflowStatus::Cancelled)
    }
}

impl TodoStatus {
    pub fn is_closed(self) -> bool {
        matches!(
            self,
            TodoStatus::Completed | TodoStatus::Blocked | TodoStatus::Skipped
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Todo {
    pub id: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub depends_on: Vec<String>,
    pub action: String,
    pub status: TodoStatus,
    pub acceptance: String,
    pub updated_at: String,
    pub note: Option<String>,
}

/// Field order is the documented schema order and defines the canonical JSON.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Document {
    pub workflow_id: String,
    pub goal: String,
    pub workspace: String,
    pub status: WorkflowStatus,
    pub created_at: String,
    pub updated_at: String,
    pub baseline: Vec<String>,
    pub constraints: Vec<String>,
    pub next_action: Option<String>,
    pub todos: Vec<Todo>,
}

pub fn parse_document(text: &str) -> Result<Document, String> {
    let value: serde_json::Value =
        serde_json::from_str(text).map_err(|error| format!("workflow document is not JSON: {error}"))?;
    parse_value(value)
}

/// Strict parse: every required field must be present, unknown fields are
/// rejected, types and enum values must match exactly.
pub fn parse_value(value: serde_json::Value) -> Result<Document, String> {
    let object = value
        .as_object()
        .ok_or_else(|| "workflow document must be an object".to_string())?;
    for key in DOC_REQUIRED {
        if !object.contains_key(key) {
            return Err(format!("workflow.{key}: missing field"));
        }
    }
    if let Some(todos) = object.get("todos").and_then(serde_json::Value::as_array) {
        for (index, todo) in todos.iter().enumerate() {
            // A non-object item is reported by the typed parse below.
            let Some(todo) = todo.as_object() else { continue };
            for key in TODO_REQUIRED {
                if !todo.contains_key(key) {
                    return Err(format!("workflow.todos[{index}].{key}: missing field"));
                }
            }
        }
    }
    serde_json::from_value(value).map_err(|error| format!("workflow: {error}"))
}

pub fn canonical(document: &Document) -> Result<String, String> {
    serde_json::to_string(document).map_err(|error| format!("workflow: {error}"))
}

pub fn pretty(document: &Document) -> Result<String, String> {
    serde_json::to_string_pretty(document).map_err(|error| format!("workflow: {error}"))
}

/// Parses RFC 3339 timestamps plus the `+HHMM` offset form (no colon). The
/// legacy validator let that form through and existing checkpoints contain it.
pub fn parse_timestamp(text: &str) -> Result<OffsetDateTime, String> {
    const MESSAGE: &str = "timestamp needs a timezone and the full RFC 3339 form";
    // The legacy validator demands an upper-case "T" and rejects a lower-case
    // "z"; keep both so the two implementations accept the same letters.
    if !text.contains('T') || text.ends_with('z') {
        return Err(MESSAGE.to_string());
    }
    let bytes = text.as_bytes();
    let fixed;
    let candidate: &str = if bytes.len() >= 5 {
        let sign = bytes[bytes.len() - 5];
        if (sign == b'+' || sign == b'-')
            && bytes[bytes.len() - 4..].iter().all(u8::is_ascii_digit)
        {
            // "+0800" -> "+08:00"
            fixed = format!("{}:{}", &text[..bytes.len() - 2], &text[bytes.len() - 2..]);
            &fixed
        } else {
            text
        }
    } else {
        text
    };
    OffsetDateTime::parse(candidate, &Rfc3339).map_err(|_| MESSAGE.to_string())
}

/// How hard to enforce the rules that v2 added.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Strictness {
    /// Anything written through v2 must satisfy every rule.
    Strict,
    /// An untouched v1 import: rules added in v2 only warn.
    Legacy,
}

#[derive(Debug, Default)]
pub struct Report {
    pub warnings: Vec<String>,
}

/// The documented cross-field rules plus the v2 additions. Error strings mirror
/// the legacy validator where the rule is the same.
pub fn validate(document: &Document, strictness: Strictness, now: OffsetDateTime) -> Result<Report, String> {
    let mut warnings = Vec::new();

    for (value, path) in [
        (document.workflow_id.as_str(), "workflow.workflow_id"),
        (document.goal.as_str(), "workflow.goal"),
        (document.workspace.trim(), "workflow.workspace"),
    ] {
        if value.is_empty() {
            return Err(format!("{path}: empty string"));
        }
    }
    for (index, item) in document.baseline.iter().enumerate() {
        if item.is_empty() {
            return Err(format!("workflow.baseline[{index}]: empty string"));
        }
    }
    for (index, item) in document.constraints.iter().enumerate() {
        if item.is_empty() {
            return Err(format!("workflow.constraints[{index}]: empty string"));
        }
    }
    if document.todos.is_empty() {
        return Err("workflow.todos: empty list".to_string());
    }

    let mut ids = HashMap::new();
    let mut todo_times = Vec::with_capacity(document.todos.len());
    for (index, todo) in document.todos.iter().enumerate() {
        let path = format!("workflow.todos[{index}]");
        if todo.id.is_empty() || todo.action.is_empty() || todo.acceptance.is_empty() {
            return Err(format!("{path}: empty string"));
        }
        if ids.insert(todo.id.as_str(), index).is_some() {
            return Err("duplicate todo IDs".to_string());
        }
        if todo.status.is_closed() && todo.note.as_deref().unwrap_or("").trim().is_empty() {
            return Err("completed/skipped/blocked todo needs a result or reason".to_string());
        }
        todo_times.push((
            format!("{path}.updated_at"),
            parse_timestamp(&todo.updated_at).map_err(|error| format!("{path}.updated_at: {error}"))?,
        ));
    }

    let created = parse_timestamp(&document.created_at)
        .map_err(|error| format!("workflow.created_at: {error}"))?;
    let updated = parse_timestamp(&document.updated_at)
        .map_err(|error| format!("workflow.updated_at: {error}"))?;

    let terminal = document.status.is_terminal();
    if terminal && document.next_action.is_some() {
        return Err("terminal workflow must have null next_action".to_string());
    }
    if !terminal && document.next_action.as_deref().unwrap_or("").trim().is_empty() {
        return Err("unfinished workflow needs next_action".to_string());
    }
    if document.status == WorkflowStatus::Completed {
        let mut skipped = 0;
        for todo in &document.todos {
            match todo.status {
                TodoStatus::Completed => {}
                TodoStatus::Skipped => skipped += 1,
                _ => return Err("completed workflow has unresolved todos".to_string()),
            }
        }
        // Older snapshots have no required/optional flag. Never infer it from free text.
        if skipped > 0 {
            let summary = if skipped == document.todos.len() {
                "all todos skipped".to_string()
            } else {
                format!("{skipped} skipped")
            };
            warnings.push(format!(
                "completed workflow has {summary}. Check each reason and reopen as blocked if required acceptance is missing."
            ));
        }
    }

    // Rules added in v2.
    if created > updated {
        match strictness {
            Strictness::Strict => return Err("created_at is after updated_at".to_string()),
            Strictness::Legacy => warnings
                .push("created_at is after updated_at (v1 import, not enforced)".to_string()),
        }
    }
    let bytes = serde_json::to_vec(document)
        .map_err(|error| format!("workflow: {error}"))?
        .len();
    if bytes > DOC_LIMIT_BYTES {
        return Err(format!("workflow: document is {bytes} bytes, limit is {DOC_LIMIT_BYTES}"));
    }
    check_strings(document, |value, path| {
        if value.len() > FIELD_LIMIT_BYTES {
            return Err(format!(
                "{path}: field is {} bytes, limit is {FIELD_LIMIT_BYTES}",
                value.len()
            ));
        }
        if let Some(kind) = find_secret(value) {
            return Err(format!("{path}: looks like a secret ({kind}); do not store it"));
        }
        Ok(())
    })?;
    validate_dependencies(&document.todos, &ids)?;
    if let Some(index) = document.next_action.as_deref().and_then(|id| ids.get(id))
        && matches!(document.todos[*index].status, TodoStatus::Completed | TodoStatus::Skipped)
    {
        warnings.push("next_action names a finished todo; check the next step".to_string());
    }
    let mut times = vec![(String::from("workflow.updated_at"), updated)];
    times.extend(todo_times);
    for (path, time) in times {
        if time > now + FUTURE_SLACK {
            warnings.push(format!("{path}: timestamp is in the future"));
        }
    }

    Ok(Report { warnings })
}

fn validate_dependencies(todos: &[Todo], ids: &HashMap<&str, usize>) -> Result<(), String> {
    if todos.iter().all(|todo| todo.depends_on.is_empty()) {
        return Ok(());
    }
    let mut children = vec![Vec::new(); todos.len()];
    let mut remaining = Vec::new();
    let mut roots = Vec::new();
    for (i, todo) in todos.iter().enumerate() {
        let mut seen = HashSet::new();
        for id in &todo.depends_on {
            let Some(&parent) = ids.get(id.as_str()) else {
                return Err(format!("todo {}: unknown dependency {id}", todo.id));
            };
            if parent == i {
                return Err(format!("todo {id} depends on itself"));
            }
            if !seen.insert(parent) {
                return Err(format!("todo {}: duplicate dependency {id}", todo.id));
            }
            children[parent].push(i);
        }
        remaining.push(seen.len());
        if seen.is_empty() {
            roots.push(i);
        }
    }

    // Propagate invalidation through completed descendants when a prerequisite reopens.
    let mut unmet = vec![false; todos.len()];
    while let Some(i) = roots.pop() {
        let invalid = unmet[i] || todos[i].status != TodoStatus::Completed;
        for &child in &children[i] {
            unmet[child] |= invalid;
            remaining[child] -= 1;
            if remaining[child] == 0 {
                roots.push(child);
            }
        }
    }
    if remaining.iter().any(|&n| n != 0) {
        return Err("cycle in todo dependencies".to_string());
    }
    let affected: Vec<_> = todos.iter().zip(unmet)
        .filter(|(todo, waiting)| *waiting && matches!(todo.status, TodoStatus::Running | TodoStatus::Completed))
        .map(|(todo, _)| todo.id.as_str())
        .collect();
    if !affected.is_empty() {
        return Err(format!(
            "unmet dependencies for running or completed todos: {}. Reopen affected work in the same update",
            id_list(&affected)
        ));
    }
    Ok(())
}

/// Visits every free-text field except the timestamps.
fn check_strings(
    document: &Document,
    mut visit: impl FnMut(&str, &str) -> Result<(), String>,
) -> Result<(), String> {
    visit(&document.workflow_id, "workflow.workflow_id")?;
    visit(&document.goal, "workflow.goal")?;
    visit(&document.workspace, "workflow.workspace")?;
    for (index, item) in document.baseline.iter().enumerate() {
        visit(item, &format!("workflow.baseline[{index}]"))?;
    }
    for (index, item) in document.constraints.iter().enumerate() {
        visit(item, &format!("workflow.constraints[{index}]"))?;
    }
    if let Some(next) = &document.next_action {
        visit(next, "workflow.next_action")?;
    }
    for (index, todo) in document.todos.iter().enumerate() {
        let path = format!("workflow.todos[{index}]");
        visit(&todo.id, &format!("{path}.id"))?;
        for dependency in &todo.depends_on {
            visit(dependency, &format!("{path}.depends_on"))?;
        }
        visit(&todo.action, &format!("{path}.action"))?;
        visit(&todo.acceptance, &format!("{path}.acceptance"))?;
        if let Some(note) = &todo.note {
            visit(note, &format!("{path}.note"))?;
        }
    }
    Ok(())
}

fn is_word_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-'
}

/// True when `prefix` occurs at a word boundary and is followed by at least
/// `run` token characters.
fn has_prefixed_run(text: &str, prefix: &str, run: usize) -> bool {
    let bytes = text.as_bytes();
    let mut from = 0;
    while let Some(offset) = text[from..].find(prefix) {
        let at = from + offset;
        let boundary = at == 0 || !is_word_byte(bytes[at - 1]);
        if boundary {
            let mut length = 0usize;
            for byte in &bytes[at + prefix.len()..] {
                if is_word_byte(*byte) {
                    length += 1;
                } else {
                    break;
                }
            }
            if length >= run {
                return true;
            }
        }
        from = at + prefix.len();
    }
    false
}

/// True for URLs that carry a password: `scheme://user:password@host`.
fn has_url_credentials(text: &str) -> bool {
    let mut rest = text;
    while let Some(at) = rest.find("://") {
        let after = &rest[at + 3..];
        let end = after
            .find(|c: char| c == '/' || c == '?' || c == '#' || c.is_whitespace())
            .unwrap_or(after.len());
        let authority = &after[..end];
        if let Some(colon) = authority.find(':') {
            let password = &authority[colon + 1..];
            if !authority[..colon].is_empty()
                && !password.is_empty()
                && password.contains('@')
            {
                return true;
            }
        }
        rest = after;
    }
    false
}

/// Returns the kind of secret-like text found, if any. The patterns are few and
/// high-precision on purpose: an honest note must never be rejected.
pub fn find_secret(text: &str) -> Option<&'static str> {
    const PREFIX_RUNS: [(&str, usize, &str); 12] = [
        ("sk-", 20, "API token"),
        ("ghp_", 36, "GitHub token"),
        ("gho_", 36, "GitHub token"),
        ("ghu_", 36, "GitHub token"),
        ("ghs_", 36, "GitHub token"),
        ("ghr_", 36, "GitHub token"),
        ("github_pat_", 22, "GitHub token"),
        ("AKIA", 16, "AWS access key id"),
        ("xoxb-", 10, "Slack token"),
        ("xoxp-", 10, "Slack token"),
        ("xoxa-", 10, "Slack token"),
        ("xoxr-", 10, "Slack token"),
    ];
    if text.contains("-----BEGIN") && text.contains("PRIVATE KEY-----") {
        return Some("private key block");
    }
    for (prefix, run, kind) in PREFIX_RUNS {
        if has_prefixed_run(text, prefix, run) {
            return Some(kind);
        }
    }
    if has_url_credentials(text) {
        return Some("URL with credentials");
    }
    None
}

/// The text that gets indexed: no JSON keys, only what a person would search for.
pub fn search_text(document: &Document) -> String {
    let mut out = String::new();
    out.push_str(&document.goal);
    out.push('\n');
    for item in &document.constraints {
        out.push_str(item);
        out.push('\n');
    }
    if let Some(next) = &document.next_action {
        out.push_str(next);
        out.push('\n');
    }
    for todo in &document.todos {
        out.push('[');
        out.push_str(todo.status.as_str());
        out.push_str("] ");
        out.push_str(&todo.action);
        out.push_str(" — ");
        out.push_str(&todo.acceptance);
        if let Some(note) = todo.note.as_deref().filter(|note| !note.is_empty()) {
            out.push_str(" — ");
            out.push_str(note);
        }
        out.push('\n');
    }
    out
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TransitionTo {
    Status(TodoStatus),
    Removed,
}

impl TransitionTo {
    pub fn as_str(&self) -> &'static str {
        match self {
            TransitionTo::Status(status) => status.as_str(),
            TransitionTo::Removed => "removed",
        }
    }
}

/// One todo status change between consecutive revisions. `from_status` is None
/// when the todo first appears.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Transition {
    pub todo_id: String,
    pub from_status: Option<TodoStatus>,
    pub to: TransitionTo,
    pub note: Option<String>,
}

#[derive(Debug, Default)]
pub struct Diff {
    pub transitions: Vec<Transition>,
    pub change: String,
}

pub fn diff(previous: Option<&Document>, next: &Document) -> Diff {
    let Some(previous) = previous else {
        return Diff {
            change: format!("created with {} todo(s)", next.todos.len()),
            transitions: added(next),
        };
    };
    let before: HashMap<&str, &Todo> = previous.todos.iter().map(|todo| (todo.id.as_str(), todo)).collect();
    let after: HashMap<&str, &Todo> = next.todos.iter().map(|todo| (todo.id.as_str(), todo)).collect();

    let mut transitions = Vec::new();
    for todo in &next.todos {
        match before.get(todo.id.as_str()) {
            None => transitions.push(Transition {
                todo_id: todo.id.clone(),
                from_status: None,
                to: TransitionTo::Status(todo.status),
                note: todo.note.clone(),
            }),
            Some(old) if old.status != todo.status => transitions.push(Transition {
                todo_id: todo.id.clone(),
                from_status: Some(old.status),
                to: TransitionTo::Status(todo.status),
                note: todo.note.clone(),
            }),
            _ => {}
        }
    }
    for old in &previous.todos {
        if !after.contains_key(old.id.as_str()) {
            transitions.push(Transition {
                todo_id: old.id.clone(),
                from_status: Some(old.status),
                to: TransitionTo::Removed,
                note: old.note.clone(),
            });
        }
    }
    let change = summarize(previous, next, &transitions);
    Diff { transitions, change }
}

fn added(document: &Document) -> Vec<Transition> {
    document
        .todos
        .iter()
        .map(|todo| Transition {
            todo_id: todo.id.clone(),
            from_status: None,
            to: TransitionTo::Status(todo.status),
            note: todo.note.clone(),
        })
        .collect()
}

fn id_list(ids: &[&str]) -> String {
    if ids.len() > 8 {
        format!("{}, …and {} more", ids[..8].join(", "), ids.len() - 8)
    } else {
        ids.join(", ")
    }
}

/// A short, bounded description of what changed between two revisions.
fn summarize(previous: &Document, next: &Document, transitions: &[Transition]) -> String {
    let mut parts: Vec<String> = Vec::new();
    if previous.status != next.status {
        parts.push(format!(
            "workflow {}->{}",
            previous.status.as_str(),
            next.status.as_str()
        ));
    }
    if previous.goal != next.goal {
        parts.push("goal edited".to_string());
    }
    if previous.workspace != next.workspace {
        parts.push("workspace changed".to_string());
    }
    if previous.baseline != next.baseline {
        parts.push("baseline changed".to_string());
    }
    if previous.constraints != next.constraints {
        parts.push("constraints changed".to_string());
    }
    if previous.next_action != next.next_action {
        parts.push("next_action changed".to_string());
    }
    let added: Vec<&str> = transitions
        .iter()
        .filter(|t| t.from_status.is_none())
        .map(|t| t.todo_id.as_str())
        .collect();
    if !added.is_empty() {
        parts.push(format!("+{} todo(s): {}", added.len(), id_list(&added)));
    }
    let dropped: Vec<&str> = transitions
        .iter()
        .filter(|t| t.to == TransitionTo::Removed)
        .map(|t| t.todo_id.as_str())
        .collect();
    if !dropped.is_empty() {
        parts.push(format!("-{} todo(s) dropped: {}", dropped.len(), id_list(&dropped)));
    }
    let moved: Vec<String> = transitions
        .iter()
        .filter(|t| t.from_status.is_some() && t.to != TransitionTo::Removed)
        .map(|t| {
            format!(
                "{} {}->{}",
                t.todo_id,
                t.from_status.map(|s| s.as_str()).unwrap_or(""),
                t.to.as_str()
            )
        })
        .collect();
    if moved.len() > 8 {
        parts.push(format!("status: {} todo(s) changed", moved.len()));
    } else if !moved.is_empty() {
        parts.push(format!("status: {}", moved.join(", ")));
    }

    let before: HashMap<&str, &Todo> = previous.todos.iter().map(|todo| (todo.id.as_str(), todo)).collect();
    let mut acceptance = Vec::new();
    let mut action = Vec::new();
    let mut dependencies = Vec::new();
    for todo in &next.todos {
        if let Some(old) = before.get(todo.id.as_str()) {
            if old.acceptance != todo.acceptance {
                acceptance.push(todo.id.as_str());
            }
            if old.action != todo.action {
                action.push(todo.id.as_str());
            }
            if old.depends_on != todo.depends_on {
                dependencies.push(todo.id.as_str());
            }
        }
    }
    if !acceptance.is_empty() {
        parts.push(format!("acceptance edited: {}", id_list(&acceptance)));
    }
    if !action.is_empty() {
        parts.push(format!("action edited: {}", id_list(&action)));
    }
    if !dependencies.is_empty() {
        parts.push(format!("dependencies edited: {}", id_list(&dependencies)));
    }
    let text = parts.join("; ");
    match text.char_indices().nth(CHANGE_LIMIT_CHARS) {
        Some((at, _)) => format!("{}…", &text[..at]),
        None => text,
    }
}

/// Whole seconds in UTC: what people write, and what sorts as text.
pub fn stamp(instant: OffsetDateTime) -> String {
    instant
        .replace_nanosecond(0)
        .expect("zero is a valid nanosecond")
        .format(&Rfc3339)
        .expect("an offset time always formats as RFC 3339")
}

/// A calendar date on its own: `2026-12-10`. A strict description, because the
/// built-in ISO 8601 parser accepts a date-time when asked for a date.
static CALENDAR_DATE: std::sync::LazyLock<Vec<time::format_description::BorrowedFormatItem<'static>>> =
    std::sync::LazyLock::new(|| {
        time::format_description::parse_borrowed::<2>("[year]-[month]-[day]")
            .expect("the calendar date description is well formed")
    });

/// `--since` accepts an RFC 3339 date-time, or a calendar date meaning midnight UTC.
pub fn parse_instant(text: &str) -> Result<OffsetDateTime, String> {
    let text = text.trim();
    if let Ok(date) = time::Date::parse(text, &*CALENDAR_DATE) {
        return Ok(date.midnight().assume_utc());
    }
    parse_timestamp(text).map_err(|_| {
        format!(
            "`{text}` is not a timestamp; use RFC 3339 (2026-12-10T00:00:00Z) or a date (2026-12-10)"
        )
    })
}

/// `--older-than` accepts a positive integer with a unit: h (hours), d (days), w (weeks).
pub fn parse_window(text: &str) -> Result<time::Duration, String> {
    let text = text.trim();
    let split = text
        .find(char::is_alphabetic)
        .ok_or_else(|| format!("`{text}` has no unit; use h, d or w, for example 30d"))?;
    let (digits, unit) = text.split_at(split);
    let amount: i64 = digits
        .trim()
        .parse()
        .map_err(|_| format!("`{text}` is not a number followed by a unit"))?;
    if !(1..=100_000).contains(&amount) {
        return Err(format!("`{text}`: the amount must be between 1 and 100000"));
    }
    let hours = match unit.trim() {
        "h" => 1,
        "d" => 24,
        "w" => 168,
        other => return Err(format!("unknown unit `{other}` in `{text}`; use h, d or w")),
    };
    Ok(time::Duration::hours(amount * hours))
}

fn present<'de, T, D>(deserializer: D) -> Result<Option<T>, D::Error>
where
    T: serde::Deserialize<'de>,
    D: serde::Deserializer<'de>,
{
    serde::Deserialize::deserialize(deserializer).map(Some)
}

/// The operations accepted by `impy patch`. Each is a JSON object with an `op`
/// field. Unknown fields are rejected, so a typo such as "notes" cannot be
/// dropped silently.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TodoSet {
    pub id: String,
    #[serde(default, deserialize_with = "present")]
    pub depends_on: Option<Vec<String>>,
    #[serde(default)]
    pub status: Option<TodoStatus>,
    #[serde(default)]
    pub action: Option<String>,
    #[serde(default)]
    pub acceptance: Option<String>,
    /// Absent leaves the note alone; present with null clears it.
    #[serde(default, deserialize_with = "present")]
    pub note: Option<Option<String>>,
    /// Defaults to the clock of the `impy` process.
    #[serde(default)]
    pub updated_at: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TodoAdd {
    pub id: String,
    #[serde(default)]
    pub depends_on: Vec<String>,
    pub action: String,
    pub acceptance: String,
    #[serde(default = "pending_status")]
    pub status: TodoStatus,
    #[serde(default)]
    pub note: Option<String>,
    #[serde(default)]
    pub updated_at: Option<String>,
    /// Insert after this todo; defaults to the end of the list.
    #[serde(default)]
    pub after: Option<String>,
}

fn pending_status() -> TodoStatus {
    TodoStatus::Pending
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
struct OptionalValue {
    value: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
struct StatusValue {
    value: WorkflowStatus,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Op {
    TodoSet(TodoSet),
    TodoAdd(TodoAdd),
    NextAction(Option<String>),
    WorkflowStatus(WorkflowStatus),
}

pub const OPS: &str = "todo.set, todo.add, next_action, workflow.status";

/// Parses the JSON array passed to `patch --ops`.
pub fn parse_ops(text: &str) -> Result<Vec<Op>, String> {
    let values: Vec<serde_json::Value> = serde_json::from_str(text)
        .map_err(|error| format!("the operations are not a JSON array: {error}"))?;
    values
        .into_iter()
        .map(|value| {
            let mut fields = value
                .as_object()
                .cloned()
                .ok_or_else(|| "an operation is not an object".to_string())?;
            let name = fields
                .remove("op")
                .and_then(|op| op.as_str().map(str::to_string))
                .ok_or_else(|| "an operation is missing its `op` field".to_string())?;
            let fields = serde_json::Value::Object(fields);
            let describe = |error: serde_json::Error| format!("`{name}`: {error}");
            Ok(match name.as_str() {
                "todo.set" => {
                    let set: TodoSet = serde_json::from_value(fields).map_err(describe)?;
                    if set.status.is_none()
                        && set.depends_on.is_none()
                        && set.action.is_none()
                        && set.acceptance.is_none()
                        && set.note.is_none()
                        && set.updated_at.is_none()
                    {
                        return Err(format!("`todo.set` for {}: nothing to change", set.id));
                    }
                    Op::TodoSet(set)
                }
                "todo.add" => Op::TodoAdd(serde_json::from_value(fields).map_err(describe)?),
                "next_action" => Op::NextAction(
                    serde_json::from_value::<OptionalValue>(fields).map_err(describe)?.value,
                ),
                "workflow.status" => Op::WorkflowStatus(
                    serde_json::from_value::<StatusValue>(fields).map_err(describe)?.value,
                ),
                other => return Err(format!("unknown op `{other}`; valid ops: {OPS}")),
            })
        })
        .collect()
}

#[derive(Debug, PartialEq, Eq)]
pub enum PatchError {
    /// A referenced todo does not exist.
    NotFound(String),
    /// The operations themselves are malformed.
    Invalid(String),
}

/// Applies operations in order to a checkpoint. The workflow's `updated_at` and
/// that of every todo the operations touch become `now` unless given. Callers
/// validate the result before saving.
pub fn apply_ops(document: &Document, ops: &[Op], now: OffsetDateTime) -> Result<Document, PatchError> {
    let workflow_id = document.workflow_id.clone();
    let mut next = document.clone();
    for op in ops {
        match op {
            Op::TodoSet(set) => {
                let todo = next
                    .todos
                    .iter_mut()
                    .find(|todo| todo.id == set.id)
                    .ok_or_else(|| {
                        PatchError::NotFound(format!("No todo {} in workflow {workflow_id}", set.id))
                    })?;
                if let Some(status) = set.status {
                    todo.status = status;
                }
                if let Some(dependencies) = &set.depends_on {
                    todo.depends_on.clone_from(dependencies);
                }
                if let Some(action) = &set.action {
                    todo.action = action.clone();
                }
                if let Some(acceptance) = &set.acceptance {
                    todo.acceptance = acceptance.clone();
                }
                if let Some(note) = &set.note {
                    todo.note = note.clone();
                }
                todo.updated_at = set.updated_at.clone().unwrap_or_else(|| stamp(now));
            }
            Op::TodoAdd(add) => {
                if next.todos.iter().any(|todo| todo.id == add.id) {
                    return Err(PatchError::Invalid(format!(
                        "todo {} already exists in workflow {workflow_id}",
                        add.id
                    )));
                }
                let position = match &add.after {
                    None => next.todos.len(),
                    Some(after) => next
                        .todos
                        .iter()
                        .position(|todo| &todo.id == after)
                        .ok_or_else(|| {
                            PatchError::NotFound(format!(
                                "No todo {after} in workflow {workflow_id}"
                            ))
                        })?
                        + 1,
                };
                next.todos.insert(
                    position,
                    Todo {
                        id: add.id.clone(),
                        depends_on: add.depends_on.clone(),
                        action: add.action.clone(),
                        status: add.status,
                        acceptance: add.acceptance.clone(),
                        updated_at: add.updated_at.clone().unwrap_or_else(|| stamp(now)),
                        note: add.note.clone(),
                    },
                );
            }
            Op::NextAction(value) => next.next_action = value.clone(),
            Op::WorkflowStatus(status) => next.status = *status,
        }
    }
    next.updated_at = stamp(now);
    Ok(next)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fixed clock: 2026-12-11T00:00:00Z.
    const NOW: OffsetDateTime = match OffsetDateTime::from_unix_timestamp(1796947200) {
        Ok(instant) => instant,
        Err(_) => panic!("hard-coded timestamp is out of range"),
    };

    fn instant(value: &str) -> OffsetDateTime {
        parse_timestamp(value).expect(value)
    }

    #[test]
    fn timestamps_seen_in_the_v1_database_parse() {
        for value in [
            "2026-12-10T23:15:00Z",
            "2026-12-06T09:52:17.464Z",
            "2026-12-10T23:15:00+08:00",
            "2026-12-06T09:52:17+0800",
            "2026-12-10T23:15:00.123456Z",
            "2026-12-10T23:15:00.1234567890Z",
        ] {
            parse_timestamp(value).unwrap_or_else(|error| panic!("{value}: {error}"));
        }
        assert_eq!(instant("2026-12-06T09:52:17+0800"), instant("2026-12-06T01:52:17Z"));
        assert_eq!(instant("2026-12-06T09:52:17+0800"), instant("2026-12-06T09:52:17+08:00"));
    }

    #[test]
    fn timestamps_outside_rfc_3339_are_rejected() {
        for value in [
            "yesterday",
            "2026-12-10T23:15:00",
            "2026-12-10 23:15:00+08:00",
            "2026-12-10T23:15+08:00",
            "2026-12-10T23:15:00+08",
            "2026-12-10T23:15:00z",
            "2026-02-30T23:15:00Z",
            "2026-12-10",
            "",
        ] {
            assert!(parse_timestamp(value).is_err(), "{value} should not parse");
        }
    }

    fn todo(id: &str, status: TodoStatus, note: Option<&str>) -> Todo {
        Todo {
            id: id.to_string(),
            depends_on: vec![],
            action: format!("do {id}"),
            status,
            acceptance: "checked".to_string(),
            updated_at: "2026-12-10T10:00:00+08:00".to_string(),
            note: note.map(str::to_string),
        }
    }

    pub(crate) fn running_document() -> Document {
        Document {
            workflow_id: "wf-1".to_string(),
            goal: "Ship the fix".to_string(),
            workspace: "/tmp/project".to_string(),
            status: WorkflowStatus::Running,
            created_at: "2026-12-10T09:00:00+08:00".to_string(),
            updated_at: "2026-12-10T10:00:00+08:00".to_string(),
            baseline: Vec::new(),
            constraints: Vec::new(),
            next_action: Some("verify".to_string()),
            todos: vec![todo("t1", TodoStatus::Completed, Some("done")), todo("t2", TodoStatus::Running, None)],
        }
    }

    #[test]
    fn strict_parse_requires_listed_fields_and_rejects_unknown_ones() {
        let document = running_document();
        let text = canonical(&document).unwrap();
        assert_eq!(parse_document(&text).unwrap(), document);

        let mut missing: serde_json::Value = serde_json::from_str(&text).unwrap();
        missing["todos"][0].as_object_mut().unwrap().remove("note").unwrap();
        assert!(parse_value(missing).unwrap_err().contains("missing field"));

        let mut unknown: serde_json::Value = serde_json::from_str(&text).unwrap();
        unknown["extra"] = serde_json::json!(1);
        assert!(parse_value(unknown).is_err());

        assert!(parse_document("{}").unwrap_err().contains("missing field"));
        assert!(parse_document("[]").unwrap_err().contains("must be an object"));
        assert!(parse_document("{").unwrap_err().contains("not JSON"));
    }

    #[test]
    fn legacy_cross_field_rules_are_enforced() {
        validate(&running_document(), Strictness::Strict, NOW).unwrap();

        let mut document = running_document();
        document.status = WorkflowStatus::Completed;
        document.next_action = None;
        assert_eq!(
            validate(&document, Strictness::Strict, NOW).unwrap_err(),
            "completed workflow has unresolved todos"
        );

        let mut document = running_document();
        document.todos[1].id = "t1".to_string();
        assert_eq!(
            validate(&document, Strictness::Strict, NOW).unwrap_err(),
            "duplicate todo IDs"
        );

        let mut document = running_document();
        document.todos[1].status = TodoStatus::Blocked;
        assert_eq!(
            validate(&document, Strictness::Strict, NOW).unwrap_err(),
            "completed/skipped/blocked todo needs a result or reason"
        );

        let mut document = running_document();
        document.updated_at = "yesterday".to_string();
        assert!(validate(&document, Strictness::Strict, NOW).unwrap_err().contains("updated_at"));
    }

    #[test]
    fn clock_skew_is_an_error_for_v2_writes_and_a_warning_for_v1_imports() {
        let mut document = running_document();
        document.created_at = "2026-12-10T12:00:00+08:00".to_string();
        assert_eq!(
            validate(&document, Strictness::Strict, NOW).unwrap_err(),
            "created_at is after updated_at"
        );
        let report = validate(&document, Strictness::Legacy, NOW).unwrap();
        assert_eq!(report.warnings.len(), 1);
        assert!(report.warnings[0].contains("created_at is after updated_at"));
    }

    #[test]
    fn future_timestamps_only_warn() {
        let mut document = running_document();
        document.updated_at = "2027-01-01T00:00:00Z".to_string();
        document.todos[0].updated_at = "2027-01-01T00:00:00Z".to_string();
        let report = validate(&document, Strictness::Strict, NOW).unwrap();
        assert_eq!(report.warnings.len(), 2);
    }

    #[test]
    fn size_limits_reject_dumps() {
        let mut document = running_document();
        document.todos[0].note = Some("x".repeat(FIELD_LIMIT_BYTES + 1));
        assert!(validate(&document, Strictness::Strict, NOW).unwrap_err().contains("bytes"));

        let mut document = running_document();
        let mut todos = Vec::new();
        for index in 0..60 {
            let mut item = todo(&format!("t{index}"), TodoStatus::Pending, None);
            item.action = "a".repeat(FIELD_LIMIT_BYTES);
            todos.push(item);
        }
        document.todos = todos;
        assert!(validate(&document, Strictness::Strict, NOW).unwrap_err().contains("document is"));
    }

    #[test]
    fn secret_patterns_hit_tokens_and_miss_honest_text() {
        for (text, kind) in [
            ("-----BEGIN RSA PRIVATE KEY-----\nMIIE", "private key block"),
            ("token: sk-abcdefghijklmnopqrstuvwxyz012345", "API token"),
            ("use ghp_abcdefghijklmnopqrstuvwxyz0123456789 now", "GitHub token"),
            ("key AKIAABCDEFGHIJKLMNOP", "AWS access key id"),
            ("xoxb-123456789012-abcdef", "Slack token"),
            ("postgres://app:s3cret@db.local:5432/x", "URL with credentials"),
        ] {
            assert_eq!(find_secret(text), Some(kind), "{text}");
        }
        for honest in [
            "task-abcdefghijklmnopqrstuvwxyz012345",
            "risk-assessment sk- short",
            "desk-abcdefghijklmnopqrstuvwxyz012345",
            "https://example.com/a:b?x=y@z",
            "git@github.com:owner/repo.git",
            "http://host:8080/health",
            "AKIA",
            "修复 mean 函数的空列表边界，检查通过",
        ] {
            assert_eq!(find_secret(honest), None, "{honest}");
        }
    }

    #[test]
    fn secrets_anywhere_in_the_document_are_rejected() {
        let mut document = running_document();
        document.todos[1].note = Some("password sk-abcdefghijklmnopqrstuvwxyz012345".to_string());
        let error = validate(&document, Strictness::Strict, NOW).unwrap_err();
        assert!(error.starts_with("workflow.todos[1].note"), "{error}");
    }

    #[test]
    fn search_text_skips_json_keys_and_keeps_todo_text() {
        let text = search_text(&running_document());
        assert!(text.contains("Ship the fix"));
        assert!(text.contains("verify"));
        assert!(text.contains("[running] do t2 — checked"));
        assert!(!text.contains("acceptance"));
        assert!(!text.contains("workflow_id"));
    }

    #[test]
    fn diff_records_added_removed_and_status_changes() {
        let first = running_document();
        let created = diff(None, &first);
        assert_eq!(created.change, "created with 2 todo(s)");
        assert_eq!(created.transitions.len(), 2);
        assert!(created.transitions.iter().all(|t| t.from_status.is_none()));

        let mut second = first.clone();
        second.todos[1].status = TodoStatus::Blocked;
        second.todos[1].note = Some("service down".to_string());
        second.todos.push(todo("t3", TodoStatus::Pending, None));
        second.todos.remove(0);
        second.status = WorkflowStatus::Blocked;
        second.next_action = Some("retry later".to_string());
        let delta = diff(Some(&first), &second);
        assert_eq!(
            delta.change,
            "workflow running->blocked; next_action changed; +1 todo(s): t3; -1 todo(s) dropped: t1; status: t2 running->blocked"
        );
        assert_eq!(
            delta.transitions,
            vec![
                Transition {
                    todo_id: "t2".to_string(),
                    from_status: Some(TodoStatus::Running),
                    to: TransitionTo::Status(TodoStatus::Blocked),
                    note: Some("service down".to_string()),
                },
                Transition {
                    todo_id: "t3".to_string(),
                    from_status: None,
                    to: TransitionTo::Status(TodoStatus::Pending),
                    note: None,
                },
                Transition {
                    todo_id: "t1".to_string(),
                    from_status: Some(TodoStatus::Completed),
                    to: TransitionTo::Removed,
                    note: Some("done".to_string()),
                },
            ]
        );
    }

    #[test]
    fn change_summary_is_bounded() {
        let first = running_document();
        let mut second = first.clone();
        second.todos[1].action = "x".repeat(5000);
        second.todos[0].action = "y".repeat(5000);
        let delta = diff(Some(&first), &second);
        assert!(delta.change.chars().count() <= CHANGE_LIMIT_CHARS + 1);
    }

    const PATCHED_AT: OffsetDateTime = match OffsetDateTime::from_unix_timestamp(1797000000) {
        Ok(instant) => instant,
        Err(_) => panic!("hard-coded timestamp is out of range"),
    };

    #[test]
    fn ops_parse_strictly_and_keep_null_apart_from_absent() {
        let ops = parse_ops(
            r#"[
                {"op":"todo.set", "id":"t2", "status":"completed", "note":"cargo test: 37 passed"},
                {"op":"todo.set", "id":"t1", "note":null},
                {"op":"todo.add", "id":"t3", "action":"Look again", "acceptance":"checked", "after":"t1"},
                {"op":"next_action", "value":"t3"},
                {"op":"next_action", "value":null},
                {"op":"workflow.status", "value":"blocked"}
            ]"#,
        )
        .unwrap();
        assert_eq!(ops.len(), 6);
        assert_eq!(
            ops[0],
            Op::TodoSet(TodoSet {
                id: "t2".to_string(),
                depends_on: None,
                status: Some(TodoStatus::Completed),
                action: None,
                acceptance: None,
                note: Some(Some("cargo test: 37 passed".to_string())),
                updated_at: None,
            })
        );
        assert!(matches!(&ops[1], Op::TodoSet(set) if set.note == Some(None)));
        assert!(matches!(&ops[4], Op::NextAction(None)));

        for (text, fragment) in [
            ("[{\"op\":\"todo.set\",\"id\":\"t1\"}]", "nothing to change"),
            ("[{\"op\":\"todo.set\",\"id\":\"t1\",\"notes\":\"x\"}]", "unknown field"),
            ("[{\"op\":\"todo.rename\",\"id\":\"t1\"}]", "unknown op"),
            ("[{\"id\":\"t1\"}]", "missing its"),
            ("[{\"op\":\"workflow.status\",\"value\":\"paused\"}]", "status"),
            ("[{\"op\":\"next_action\",\"value\":5}]", "invalid type"),
            ("{}", "not a JSON array"),
        ] {
            let error = parse_ops(text).unwrap_err();
            assert!(error.contains(fragment), "{text}: {error}");
        }
    }

    #[test]
    fn ops_apply_in_order_and_stamp_only_what_they_touch() {
        let first = running_document();
        let ops = parse_ops(
            r#"[
                {"op":"todo.set", "id":"t2", "status":"completed", "note":"done"},
                {"op":"todo.add", "id":"t3", "action":"Look again", "acceptance":"checked", "after":"t1"},
                {"op":"next_action", "value":"t3"},
                {"op":"workflow.status", "value":"interrupted"}
            ]"#,
        )
        .unwrap();
        let next = apply_ops(&first, &ops, PATCHED_AT).unwrap();
        let stamped = stamp(PATCHED_AT);
        assert_eq!(next.updated_at, stamped);
        assert_eq!(next.status, WorkflowStatus::Interrupted);
        assert_eq!(next.next_action.as_deref(), Some("t3"));
        assert_eq!(next.todos.iter().map(|todo| todo.id.as_str()).collect::<Vec<_>>(), ["t1", "t3", "t2"]);
        assert_eq!(next.todos[0].updated_at, first.todos[0].updated_at, "untouched todos keep their time");
        assert_eq!(next.todos[1].updated_at, stamped);
        assert_eq!(next.todos[1].status, TodoStatus::Pending);
        assert_eq!(next.todos[2].status, TodoStatus::Completed);
        assert_eq!(next.todos[2].note.as_deref(), Some("done"));
        assert_eq!(next.todos[2].updated_at, stamped);
        validate(&next, Strictness::Strict, PATCHED_AT).unwrap();

        let cleared = apply_ops(
            &next,
            &parse_ops(r#"[{"op":"todo.set","id":"t2","note":null,"updated_at":"2026-12-10T11:00:00+08:00"}]"#).unwrap(),
            PATCHED_AT,
        )
        .unwrap();
        assert_eq!(cleared.todos[2].note, None);
        assert_eq!(cleared.todos[2].updated_at, "2026-12-10T11:00:00+08:00");
    }

    #[test]
    fn ops_name_todos_that_must_exist() {
        let first = running_document();
        let missing = apply_ops(&first, &parse_ops(r#"[{"op":"todo.set","id":"nope","status":"skipped"}]"#).unwrap(), PATCHED_AT);
        assert_eq!(missing.unwrap_err(), PatchError::NotFound("No todo nope in workflow wf-1".to_string()));
        let after = apply_ops(&first, &parse_ops(r#"[{"op":"todo.add","id":"t9","action":"a","acceptance":"b","after":"nope"}]"#).unwrap(), PATCHED_AT);
        assert!(matches!(after.unwrap_err(), PatchError::NotFound(message) if message.contains("No todo nope")));
        let duplicate = apply_ops(&first, &parse_ops(r#"[{"op":"todo.add","id":"t1","action":"a","acceptance":"b"}]"#).unwrap(), PATCHED_AT);
        assert!(matches!(duplicate.unwrap_err(), PatchError::Invalid(message) if message.contains("already exists")));
    }

    #[test]
    fn since_and_window_parse_the_forms_the_help_promises() {
        assert_eq!(
            parse_instant("2026-12-10").unwrap(),
            parse_timestamp("2026-12-10T00:00:00Z").unwrap()
        );
        assert_eq!(
            parse_instant(" 2026-12-06T09:52:17+0800 ").unwrap(),
            parse_timestamp("2026-12-06T01:52:17Z").unwrap()
        );
        for bad in ["yesterday", "2026-13-01", "2026-12-10T23:15:00", ""] {
            assert!(parse_instant(bad).is_err(), "{bad}");
        }
        assert_eq!(parse_window("30d").unwrap(), time::Duration::hours(720));
        assert_eq!(parse_window(" 2w ").unwrap(), time::Duration::hours(336));
        assert_eq!(parse_window("6h").unwrap(), time::Duration::hours(6));
        for (bad, fragment) in [
            ("30", "no unit"),
            ("30x", "unknown unit"),
            ("d", "not a number"),
            ("-1d", "between 1 and"),
            ("0d", "between 1 and"),
            ("", "no unit"),
        ] {
            assert!(parse_window(bad).unwrap_err().contains(fragment), "{bad}");
        }
    }
}
