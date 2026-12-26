//! End-to-end tests of the `impy` binary against a throwaway state directory.
//!
//! The binary derives its store from its own location, so isolation comes from
//! `IMPY_STATE_DIR`, not from `HOME`.

use rusqlite::{params, Connection};
use serde_json::{json, Value};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

const V1_DDL: &str = include_str!("../migrations/0001_v1.sql");

struct Home {
    dir: PathBuf,
}

impl Home {
    fn new(tag: &str) -> Home {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "impy-{tag}-{}-{nanos}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        Home { dir }
    }

    fn db(&self) -> PathBuf {
        self.dir.join("workflow.sqlite3")
    }

    /// Opens the database the way a v2 connection does, foreign keys included.
    fn open(&self) -> Connection {
        let conn = Connection::open(self.db()).unwrap();
        conn.pragma_update(None, "foreign_keys", "ON").unwrap();
        conn
    }

    fn run(&self, args: &[&str], stdin: Option<&str>) -> Output {
        run_in(&self.dir, args, stdin)
    }

    fn run_json(&self, args: &[&str]) -> (i32, Value) {
        let mut full: Vec<&str> = args.to_vec();
        full.extend(["--format", "json"]);
        let output = self.run(&full, None);
        let code = output.status.code().unwrap_or(-1);
        assert_eq!(code, 0, "{} failed: {}", args.join(" "), stderr(&output));
        (code, serde_json::from_slice(&output.stdout).unwrap_or_else(|error| {
            panic!("{} printed invalid JSON ({error}): {}", args.join(" "), stdout(&output))
        }))
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn run_in(dir: &Path, args: &[&str], stdin: Option<&str>) -> Output {
    spawn_in(dir, args, stdin).wait_with_output().unwrap()
}

fn spawn_in(dir: &Path, args: &[&str], stdin: Option<&str>) -> Child {
    let mut command = Command::new(env!("CARGO_BIN_EXE_impy"));
    command
        .args(args)
        .env("IMPY_STATE_DIR", dir)
        .stdin(if stdin.is_some() { Stdio::piped() } else { Stdio::null() })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command.spawn().unwrap();
    if let Some(input) = stdin {
        child
            .stdin
            .take()
            .unwrap()
            .write_all(input.as_bytes())
            .unwrap();
    }
    child
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn example() -> Value {
    serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../references/workflow.example.json"
    )))
    .unwrap()
}

fn completed(mut document: Value) -> Value {
    document["status"] = json!("completed");
    document["next_action"] = Value::Null;
    for todo in document["todos"].as_array_mut().unwrap() {
        todo["status"] = json!("completed");
        todo["note"] = json!("verified by the test");
    }
    document
}

fn zh_document(id: &str, workspace: &str) -> Value {
    json!({
        "workflow_id": id,
        "goal": "修复 mean 函数的空列表边界",
        "workspace": workspace,
        "status": "completed",
        "created_at": "2026-12-10T09:00:00+08:00",
        "updated_at": "2026-12-10T10:00:00+08:00",
        "baseline": [],
        "constraints": ["read-only review"],
        "next_action": null,
        "todos": [{
            "id": "t1",
            "action": "修复空列表",
            "status": "completed",
            "acceptance": "mean([]) == 0",
            "updated_at": "2026-12-10T10:00:00+08:00",
            "note": "空列表边界已修复，检查通过"
        }]
    })
}

fn en_document(id: &str, workspace: &str) -> Value {
    json!({
        "workflow_id": id,
        "goal": "Run the retry migration",
        "workspace": workspace,
        "status": "blocked",
        "created_at": "2026-12-10T09:00:00Z",
        "updated_at": "2026-12-10T10:00:00Z",
        "baseline": [],
        "constraints": ["review only"],
        "next_action": "retry later",
        "todos": [{
            "id": "t1",
            "action": "Call the service",
            "status": "blocked",
            "acceptance": "200 OK",
            "updated_at": "2026-12-10T10:00:00Z",
            "note": "sqlite migration left the service \"down\""
        }]
    })
}

fn ids(hits: &Value) -> Vec<String> {
    hits.as_array()
        .unwrap()
        .iter()
        .map(|hit| hit["workflow_id"].as_str().unwrap().to_string())
        .collect()
}

fn count(conn: &Connection, sql: &str) -> i64 {
    conn.query_row(sql, [], |row| row.get(0)).unwrap()
}

fn save(home: &Home, document: &Value) {
    let output = home.run(&["save"], Some(&document.to_string()));
    assert_eq!(output.status.code(), Some(0), "save failed: {}", stderr(&output));
}

/// A v1 database built the way the legacy script leaves one behind, including
/// the `+0800` offset form and a created_at that is after updated_at.
fn build_v1(home: &Home) -> (Value, Value, PathBuf, PathBuf) {
    std::fs::create_dir_all(home.db().parent().unwrap()).unwrap();
    let ws_a = home.dir.join("ws-a");
    let ws_b = home.dir.join("ws-b");
    std::fs::create_dir_all(&ws_a).unwrap();
    std::fs::create_dir_all(&ws_b).unwrap();
    let a = ws_a.to_str().unwrap();
    let b = ws_b.to_str().unwrap();

    let conn = Connection::open(home.db()).unwrap();
    conn.execute_batch(V1_DDL).unwrap();
    conn.pragma_update(None, "user_version", 1).unwrap();
    conn.execute(
        "INSERT INTO workflow(workflow_id, goal, workspace, status, created_at, updated_at, next_action)
         VALUES ('w1', '修复 mean 函数的空列表边界', ?1, 'completed',
                 '2026-12-06T10:00:00+0800', '2026-12-06T09:52:17+0800', NULL)",
        [a],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO workflow(workflow_id, goal, workspace, status, created_at, updated_at, next_action)
         VALUES ('w2', 'Ship the retry fix', ?1, 'blocked',
                 '2026-12-10T01:00:00.464Z', '2026-12-10T02:00:00.464Z', 'retry later')",
        [b],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO baseline(workflow_id, position, value) VALUES ('w1', 0, 'base: abc123; head: def456')",
        [],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO constraint_item(workflow_id, position, value) VALUES ('w1', 0, 'Read-only review')",
        [],
    )
    .unwrap();
    for (position, id, action, status, acceptance, note) in [
        (0, "t1", "修复空列表", "completed", "mean([]) == 0", "空列表边界已修复，检查通过"),
        (1, "t2", "补回归测试", "skipped", "check.py 覆盖空输入", "out of scope"),
    ] {
        conn.execute(
            "INSERT INTO todo(workflow_id, position, id, action, status, acceptance, updated_at, note)
             VALUES ('w1', ?1, ?2, ?3, ?4, ?5, '2026-12-06T09:52:17+0800', ?6)",
            params![position, id, action, status, acceptance, note],
        )
        .unwrap();
    }
    conn.execute(
        "INSERT INTO todo(workflow_id, position, id, action, status, acceptance, updated_at, note)
         VALUES ('w2', 0, 't1', 'Call the service', 'blocked', '200 OK', '2026-12-10T02:00:00.464Z', 'service down')",
        [],
    )
    .unwrap();

    let first = json!({
        "workflow_id": "w1",
        "goal": "修复 mean 函数的空列表边界",
        "workspace": a,
        "status": "completed",
        "created_at": "2026-12-06T10:00:00+0800",
        "updated_at": "2026-12-06T09:52:17+0800",
        "baseline": ["base: abc123; head: def456"],
        "constraints": ["Read-only review"],
        "next_action": null,
        "todos": [
            {"id": "t1", "action": "修复空列表", "status": "completed", "acceptance": "mean([]) == 0",
             "updated_at": "2026-12-06T09:52:17+0800", "note": "空列表边界已修复，检查通过"},
            {"id": "t2", "action": "补回归测试", "status": "skipped", "acceptance": "check.py 覆盖空输入",
             "updated_at": "2026-12-06T09:52:17+0800", "note": "out of scope"},
        ]
    });
    let second = json!({
        "workflow_id": "w2",
        "goal": "Ship the retry fix",
        "workspace": b,
        "status": "blocked",
        "created_at": "2026-12-10T01:00:00.464Z",
        "updated_at": "2026-12-10T02:00:00.464Z",
        "baseline": [],
        "constraints": [],
        "next_action": "retry later",
        "todos": [
            {"id": "t1", "action": "Call the service", "status": "blocked", "acceptance": "200 OK",
             "updated_at": "2026-12-10T02:00:00.464Z", "note": "service down"},
        ]
    });
    (first, second, ws_a, ws_b)
}

#[test]
fn save_show_history_roundtrip() {
    let home = Home::new("roundtrip");
    let mut first = example();

    let saved = home.run(&["save"], Some(&first.to_string()));
    assert_eq!(saved.status.code(), Some(0), "{}", stderr(&saved));
    assert_eq!(stdout(&saved).trim(), home.db().to_str().unwrap());
    assert_eq!(home.run_json(&["show", "example-review"]).1, first);

    first["todos"][0]["status"] = json!("completed");
    first["todos"][0]["note"] = json!("Baseline and callers confirmed");
    let file = home.dir.join("doc.json");
    std::fs::write(&file, first.to_string()).unwrap();
    let saved = home.run(&["save", file.to_str().unwrap()], None);
    assert_eq!(saved.status.code(), Some(0), "{}", stderr(&saved));

    let (_, history) = home.run_json(&["history", "example-review"]);
    assert_eq!(history.as_array().unwrap().len(), 2);
    assert_eq!(history[0]["change"], "created with 3 todo(s)");
    assert_eq!(history[0]["skill_version"], Value::Null);
    assert_eq!(history[1]["change"], "status: todo-1 running->completed");
    assert_eq!(home.run_json(&["show", "example-review"]).1, first);
    assert_eq!(
        home.run_json(&["show", "example-review", "--revision", "1"]).1,
        example()
    );

    let conn = home.open();
    assert_eq!(count(&conn, "SELECT count(*) FROM workflow_revision"), 2);
    let transition: (String, Option<String>, String) = conn
        .query_row(
            "SELECT todo_id, from_status, to_status FROM todo_transition WHERE revision = 2",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .unwrap();
    assert_eq!(
        transition,
        ("todo-1".to_string(), Some("running".to_string()), "completed".to_string())
    );

    let checked = home.run(&["validate", "example-review"], None);
    assert_eq!(checked.status.code(), Some(0), "{}", stderr(&checked));
    assert_eq!(stdout(&checked).trim(), "Valid checkpoint");
    let (_, info) = home.run_json(&["info"]);
    assert_eq!(info["schema_version"], 2);
    assert_eq!(info["journal_mode"], "wal");
    assert_eq!(info["counts"]["workflows"], 1);
    assert_eq!(info["counts"]["revisions"], 2);
    assert_eq!(info["counts"]["transitions"], 4);

    let text = stdout(&home.run(&["show", "example-review"], None));
    assert!(text.starts_with("# revision 2  saved_at 20"), "{text}");
}

#[test]
fn legacy_cli_parity_messages() {
    let home = Home::new("parity");

    let missing = home.run(&["validate", "missing"], None);
    assert_eq!(missing.status.code(), Some(2));
    assert!(stderr(&missing).contains("No workflow missing"), "{}", stderr(&missing));

    let mut invalid = example();
    invalid["status"] = json!("completed");
    invalid["next_action"] = Value::Null;
    let rejected = home.run(&["save"], Some(&invalid.to_string()));
    assert_eq!(rejected.status.code(), Some(1));
    assert!(stderr(&rejected).contains("completed workflow has unresolved todos"));
    let fresh = Home::new("parity-fresh");
    let untouched = fresh.run(&["save"], Some(&invalid.to_string()));
    assert_eq!(untouched.status.code(), Some(1));
    assert!(!fresh.db().exists(), "an invalid save must not create the database");

    let document = example();
    let file = home.dir.join("legacy.json");
    std::fs::write(&file, document.to_string()).unwrap();
    let imported = home.run(&["migrate", file.to_str().unwrap()], None);
    assert_eq!(imported.status.code(), Some(0), "{}", stderr(&imported));
    assert_eq!(stdout(&imported).trim(), home.db().to_str().unwrap());

    assert_eq!(stdout(&home.run(&["find", "/absolute/path/to/project"], None)), "example-review\n");
    assert_eq!(stdout(&home.run(&["find", "/nowhere"], None)), "");

    let extra = home.run(&["save", "a", "b"], None);
    assert_eq!(extra.status.code(), Some(1));
    let negative = home.run(&["save", "--expect-revision", "-1"], Some(&document.to_string()));
    assert_eq!(negative.status.code(), Some(1));

    let document_check = home.run(&["validate", "--doc"], Some(&document.to_string()));
    assert_eq!(document_check.status.code(), Some(0), "{}", stderr(&document_check));
    assert_eq!(stdout(&document_check).trim(), "Valid checkpoint");
    let document_bad = home.run(&["validate", "--doc", file.to_str().unwrap(), "--format", "json"], None);
    assert_eq!(document_bad.status.code(), Some(0));
    assert_eq!(serde_json::from_slice::<Value>(&document_bad.stdout).unwrap()["revision"], Value::Null);

    let unknown_revision = home.run(&["show", "example-review", "--revision", "9"], None);
    assert_eq!(unknown_revision.status.code(), Some(2));
    assert!(stderr(&unknown_revision).contains("No revision 9 for workflow example-review"));

    let empty = Home::new("parity-empty");
    let (_, info) = empty.run_json(&["info"]);
    assert_eq!(info["exists"], false);
    assert!(!empty.db().exists(), "info must not create the database");
}

#[test]
fn fts_search_phrase_like_and_filters() {
    let home = Home::new("fts");
    let zh = zh_document("zh", "/work/a");
    let en = en_document("en", "/work/b");
    save(&home, &zh);
    save(&home, &en);

    let (_, hits) = home.run_json(&["search", "空列表边界"]);
    assert_eq!(ids(&hits), ["zh"]);
    assert!(hits[0]["snippet"].as_str().unwrap().contains("[空列表边界]"), "{hits}");
    assert!(hits[0]["rank"].as_f64().unwrap() < 0.0, "bm25 ranks are negative");

    // Two characters: below the trigram minimum, served by LIKE.
    let (_, hits) = home.run_json(&["search", "修复"]);
    assert_eq!(ids(&hits), ["zh"]);
    assert_eq!(hits[0]["rank"], 0.0);

    let (_, hits) = home.run_json(&["search", "SQLite MIGRATION"]);
    assert_eq!(ids(&hits), ["en"]);
    let (_, hits) = home.run_json(&["search", "review"]);
    assert_eq!(ids(&hits).len(), 2);
    let (_, hits) = home.run_json(&["search", "review", "--limit", "1"]);
    assert_eq!(ids(&hits).len(), 1);
    let (_, hits) = home.run_json(&["search", "review", "--status", "blocked"]);
    assert_eq!(ids(&hits), ["en"]);
    let (_, hits) = home.run_json(&["search", "review", "--workspace", "/work/a"]);
    assert_eq!(ids(&hits), ["zh"]);
    let (_, hits) = home.run_json(&["search", "review", "--workspace", "/work/zzz"]);
    assert_eq!(hits, json!([]));

    // Special characters are literal, not FTS5 syntax.
    // FTS5 syntax characters are matched literally inside the phrase.
    let (_, hits) = home.run_json(&["search", "mean([]) == 0"]);
    assert_eq!(ids(&hits), ["zh"]);

    // A double quote cannot be written as an FTS5 phrase. It is data, not
    // syntax: the quoted form matches nothing, the literal text does.
    let (_, hits) = home.run_json(&["search", "\"mean([]) == 0\""]);
    assert_eq!(hits, json!([]));
    let (_, hits) = home.run_json(&["search", "service \"down\""]);
    assert_eq!(ids(&hits), ["en"]);

    // Results name the newest revision that matches, not the newest revision.
    let mut quieter = zh.clone();
    quieter["goal"] = json!("quiet follow-up");
    quieter["todos"][0]["note"] = json!("all quiet here");
    save(&home, &quieter);
    let (_, hits) = home.run_json(&["search", "空列表边界"]);
    assert_eq!(ids(&hits), ["zh"]);
    assert_eq!(hits[0]["revision"], 1);

    let empty_query = home.run(&["search", "   "], None);
    assert_eq!(empty_query.status.code(), Some(1));
}

#[test]
fn upgrade_from_v1_preserves_every_workflow() {
    let home = Home::new("upgrade");
    let (first, second, ws_a, ws_b) = build_v1(&home);

    let before = home.run(&["show", "w1"], None);
    assert_eq!(before.status.code(), Some(4));
    assert!(stderr(&before).contains("impy upgrade-db"), "{}", stderr(&before));

    let upgraded = home.run(&["upgrade-db"], None);
    assert_eq!(upgraded.status.code(), Some(0), "{}", stderr(&upgraded));
    let report = stdout(&upgraded);
    assert!(report.contains("workflows imported: 2"), "{report}");
    let backup = report
        .lines()
        .find_map(|line| line.strip_prefix("backup: "))
        .expect("backup path");
    let backup_db = Connection::open(backup).unwrap();
    assert_eq!(
        backup_db.query_row("PRAGMA user_version", [], |row| row.get::<_, i64>(0)).unwrap(),
        1,
        "the backup is the untouched v1 database"
    );
    assert_eq!(count(&backup_db, "SELECT count(*) FROM workflow"), 2);

    let (_, info) = home.run_json(&["info"]);
    assert_eq!(info["schema_version"], 2);
    assert_eq!(info["journal_mode"], "wal");
    assert_eq!(info["counts"]["workflows"], 2);
    assert_eq!(info["counts"]["revisions"], 2);
    assert_eq!(info["counts"]["transitions"], 3);

    assert_eq!(home.run_json(&["show", "w1"]).1, first);
    assert_eq!(home.run_json(&["show", "w2"]).1, second);
    let (_, history) = home.run_json(&["history", "w1"]);
    assert_eq!(
        history,
        json!([{
            "revision": 1,
            "saved_at": "2026-12-06T09:52:17+0800",
            "skill_version": null,
            "change": "imported from v1",
        }])
    );

    // Legacy text is preserved verbatim, including the offset without a colon.
    assert_eq!(first["created_at"], "2026-12-06T10:00:00+0800");

    // The clock skew only warns while the workflow is still the untouched import...
    let checked = home.run(&["validate", "w1"], None);
    assert_eq!(checked.status.code(), Some(0), "{}", stderr(&checked));
    assert!(stderr(&checked).contains("created_at is after updated_at"), "{}", stderr(&checked));
    assert_eq!(stderr(&home.run(&["validate", "w2"], None)), "");
    // ...and is a hard error once the same document goes through a v2 save.
    let resaved = home.run(&["save"], Some(&first.to_string()));
    assert_eq!(resaved.status.code(), Some(1));
    assert!(stderr(&resaved).contains("created_at is after updated_at"));

    let (_, hits) = home.run_json(&["search", "空列表边界"]);
    assert_eq!(ids(&hits), ["w1"]);
    let (_, hits) = home.run_json(&["search", "服务"]);
    assert_eq!(hits, json!([]));
    assert_eq!(stdout(&home.run(&["find", ws_a.to_str().unwrap()], None)), "w1\n");
    assert_eq!(stdout(&home.run(&["find", ws_b.to_str().unwrap()], None)), "w2\n");

    let again = home.run(&["upgrade-db", "--format", "json"], None);
    assert_eq!(serde_json::from_slice::<Value>(&again.stdout).unwrap()["result"], "already-v2");

    let conn = home.open();
    conn.execute_batch("INSERT INTO workflow_revision_fts(workflow_revision_fts) VALUES ('integrity-check')")
        .unwrap();

    // A snapshot edited outside the tool no longer matches its revision.
    conn.execute("UPDATE workflow SET goal = 'tampered' WHERE workflow_id = 'w1'", [])
        .unwrap();
    let tampered = home.run(&["validate", "w1"], None);
    assert_eq!(tampered.status.code(), Some(1));
    assert!(stderr(&tampered).contains("snapshot differs from revision 1"), "{}", stderr(&tampered));
    let found = home.run(&["find", ws_a.to_str().unwrap()], None);
    assert_eq!(stdout(&found), "");
    assert!(stderr(&found).contains("Invalid checkpoint w1"), "{}", stderr(&found));

    // The v1 write pattern (delete the workflow row, insert it again) must fail
    // loudly instead of taking the revision history with it.
    let deleted = conn.execute("DELETE FROM workflow WHERE workflow_id = 'w1'", []);
    assert!(deleted.is_err(), "{deleted:?}");
    assert!(deleted.unwrap_err().to_string().contains("FOREIGN KEY"));
    drop(conn);
    assert_eq!(home.run_json(&["show", "w1"]).1["todos"].as_array().unwrap().len(), 2);
}

#[test]
fn only_a_write_restores_wal_after_a_legacy_tool_changes_journal_mode() {
    let home = Home::new("restore-wal");
    let (first, _, _, _) = build_v1(&home);
    home.run_json(&["upgrade-db"]);

    // Model the on-disk effect of opening the upgraded database with a v1 tool.
    let conn = home.open();
    let mode: String = conn
        .query_row("PRAGMA journal_mode=DELETE", [], |row| row.get(0))
        .unwrap();
    assert_eq!(mode, "delete");
    drop(conn);

    assert_eq!(home.run_json(&["info"]).1["journal_mode"], "delete");
    assert_eq!(home.run_json(&["validate", "w1"]).1["valid"], true);
    assert_eq!(home.run_json(&["info"]).1["journal_mode"], "delete");
    assert_eq!(home.run_json(&["show", "w1"]).1, first);
    save(&home, &example());
    assert_eq!(home.run_json(&["info"]).1["journal_mode"], "wal");
}

#[test]
fn queries_do_not_create_a_checkpoint_store() {
    let home = Home::new("query-missing");
    let absent = home.dir.join("state");
    for args in [
        &["list"][..],
        &["find", "."],
        &["search", "example"],
        &["info"],
    ] {
        let output = run_in(&absent, args, None);
        assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    }
    for command in ["show", "history", "validate"] {
        let output = run_in(&absent, &[command, "missing"], None);
        assert_eq!(output.status.code(), Some(2), "{}", stderr(&output));
    }
    assert!(!absent.exists());
}

#[test]
fn concurrent_reads_observe_one_checkpoint_revision() {
    use std::sync::Barrier;

    let home = Home::new("concurrent-reads");
    let mut document = example();
    document["goal"] = json!("1");
    document["baseline"] = json!(["1"]);
    let workspace = document["workspace"].as_str().unwrap().to_owned();
    save(&home, &document);

    let start = Barrier::new(4);
    std::thread::scope(|scope| {
        scope.spawn(|| {
            let mut document = document;
            start.wait();
            for revision in 2..=81 {
                document["goal"] = json!(revision.to_string());
                document["baseline"] = json!([revision.to_string()]);
                save(&home, &document);
            }
        });
        for _ in 0..3 {
            scope.spawn(|| {
                start.wait();
                for _ in 0..40 {
                    let result = home.run(&["show", "example-review"], None);
                    assert_eq!(result.status.code(), Some(0), "{}", stderr(&result));
                    let text = stdout(&result);
                    let (header, body) = text.split_once('\n').unwrap();
                    let revision = header.split_whitespace().nth(2).unwrap();
                    let document: Value = serde_json::from_str(body).unwrap();
                    assert_eq!(document["goal"], revision);
                    assert_eq!(document["baseline"], json!([revision]));
                    assert_eq!(home.run_json(&["validate", "example-review"]).1["valid"], true);
                    assert_eq!(home.run_json(&["find", workspace.as_str()]).1, json!(["example-review"]));
                }
            });
        }
    });
}

#[cfg(unix)]
#[test]
fn checkpoint_and_upgrade_backup_have_private_modes() {
    use std::os::unix::fs::PermissionsExt;

    let permissions = |path: &Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
    let home = Home::new("private-files");
    let new_state = home.dir.join("state");
    let saved = run_in(&new_state, &["save"], Some(&example().to_string()));
    assert_eq!(saved.status.code(), Some(0), "{}", stderr(&saved));
    assert_eq!(permissions(new_state.as_path()), 0o700);
    assert_eq!(permissions(new_state.join("workflow.sqlite3").as_path()), 0o600);

    let legacy = Home::new("private-backup");
    build_v1(&legacy);
    std::fs::set_permissions(legacy.db(), std::fs::Permissions::from_mode(0o644)).unwrap();
    let (_, upgrade) = legacy.run_json(&["upgrade-db"]);
    assert_eq!(permissions(legacy.db().as_path()), 0o600);
    assert_eq!(permissions(Path::new(upgrade["backup"].as_str().unwrap())), 0o600);
}

#[test]
fn relative_workspaces_are_bound_on_save_and_legacy_ones_can_be_rebound() {
    let home = Home::new("workspace-origin");
    let (mut legacy, _, a, b) = build_v1(&home);
    home.open().execute("UPDATE workflow SET workspace = '.' WHERE workflow_id = 'w1'", []).unwrap();
    home.run_json(&["upgrade-db"]);
    let a = a.to_str().unwrap();
    let b = b.to_str().unwrap();
    assert_eq!(home.run_json(&["show", "w1"]).1["workspace"], ".");
    assert_eq!(home.run_json(&["find", a]).1, json!([]));
    assert_eq!(home.run_json(&["find", b]).1, json!(["w2"]));
    assert_eq!(home.run_json(&["list", "--workspace", a]).1["checkpoints"], json!([]));
    assert_eq!(home.run_json(&["search", "空列表", "--workspace", a]).1, json!([]));

    legacy["created_at"] = legacy["updated_at"].clone();
    legacy["workspace"] = json!(".");
    let ambiguous = home.run(&["save", "--expect-revision", "1"], Some(&legacy.to_string()));
    assert_eq!(ambiguous.status.code(), Some(1), "{}", stderr(&ambiguous));
    assert!(stderr(&ambiguous).contains("use an absolute path"));
    legacy["workspace"] = json!(a);
    let saved = home.run(&["save", "--expect-revision", "1"], Some(&legacy.to_string()));
    assert_eq!(saved.status.code(), Some(0), "{}", stderr(&saved));
    assert_eq!(home.run_json(&["find", a]).1, json!(["w1"]));
    assert_eq!(home.run_json(&["show", "w1", "--revision", "1"]).1["workspace"], ".");

    let mut new = example();
    new["workspace"] = json!(".");
    let mut child = Command::new(env!("CARGO_BIN_EXE_impy"))
        .arg("save")
        .current_dir(a)
        .env("IMPY_STATE_DIR", &home.dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(new.to_string().as_bytes()).unwrap();
    assert!(child.wait().unwrap().success());
    assert_eq!(home.run_json(&["find", a]).1, json!(["example-review", "w1"]));
    assert_eq!(home.run_json(&["find", b]).1, json!(["w2"]));
}

#[test]
fn array_todo_is_rejected_before_save() {
    let home = Home::new("todo-object");
    let mut doc = example();
    doc["todos"][0] = json!(["todo-1", [], "read", "running", "done", "2026-11-13T00:00:00Z", null]);
    for args in [&["validate", "--doc"][..], &["save"]] {
        let output = home.run(args, Some(&doc.to_string()));
        assert_eq!(output.status.code(), Some(1));
        assert!(stderr(&output).contains("todos[0]"));
    }
    assert!(!home.db().exists());
}

#[test]
fn writes_cannot_adopt_a_changed_snapshot() {
    let home = Home::new("snapshot");
    let mut doc = example();
    doc["todos"][1]["depends_on"] = json!(["todo-1"]);
    save(&home, &doc);
    home.open().execute("UPDATE todo SET depends_on='[]' WHERE id='todo-2'", []).unwrap();
    let ops = r#"[{"op":"todo.set","id":"todo-1","note":"reviewed"}]"#;
    let result = home.run(&["patch", "example-review", "--expect-revision", "1", "--ops", ops], None);
    assert_eq!(result.status.code(), Some(1));
    assert!(stderr(&result).contains("snapshot differs"));
    let snapshot = home.run_json(&["show", "example-review"]).1;
    let replacement = home.run(&["save", "--expect-revision", "1"], Some(&snapshot.to_string()));
    assert_eq!(replacement.status.code(), Some(1));
    assert!(stderr(&replacement).contains("snapshot differs"));
    assert_eq!(count(&home.open(), "SELECT count(*) FROM workflow_revision"), 1);
    assert_eq!(home.run_json(&["show", "example-review", "--revision", "1"]).1, doc);
}

#[test]
fn revision_mismatch_and_missing_history_are_invalid() {
    let home = Home::new("revision-integrity");
    save(&home, &example());
    for sql in ["UPDATE workflow SET revision=2", "UPDATE workflow SET revision=1; DELETE FROM workflow_revision"] {
        home.open().execute_batch(sql).unwrap();
        for command in ["validate", "ready"] {
            let output = home.run(&[command, "example-review"], None);
            assert_eq!(output.status.code(), Some(1), "{sql}: {command}");
            assert!(stderr(&output).contains("revision"));
        }
        let result = home.run(&["save"], Some(&example().to_string()));
        assert_eq!(result.status.code(), Some(1));
        assert!(stderr(&result).contains("revision"));
    }
}

#[test]
fn ready_text_keeps_one_row_per_task_without_changing_json() {
    let home = Home::new("ready-lines");
    let id = "flow\nid";
    let mut doc = en_document(id, "/workspace");
    doc["todos"][0]["id"] = json!("t\t1");
    doc["todos"][0]["action"] = json!("call\rservice");
    doc["todos"][0]["note"] = json!("offline\nready\tfake\tstart\u{1b}[0m");
    save(&home, &doc);
    let output = home.run(&["ready", id], None);
    assert!(output.status.success());
    let text = stdout(&output);
    assert_eq!(text.lines().count(), 2, "{text}");
    assert_eq!(text.matches('\t').count(), 2);
    assert!(!text.contains(['\r', '\u{1b}']));
    let view = home.run_json(&["ready", id]).1;
    assert_eq!(view["ready"], json!([]));
    assert_eq!(view["blocked"][0]["note"], doc["todos"][0]["note"]);
}

#[test]
fn failed_first_dependency_write_preserves_v2() {
    let home = Home::new("rollback");
    let mut doc = example();
    save(&home, &doc);
    home.open().execute_batch(
        "CREATE TRIGGER fail_insert BEFORE INSERT ON todo
         BEGIN SELECT RAISE(ABORT, 'simulated failure'); END;"
    ).unwrap();
    doc["todos"][1]["depends_on"] = json!(["todo-1"]);
    let result = home.run(&["save"], Some(&doc.to_string()));
    assert_eq!(result.status.code(), Some(5));
    assert!(stderr(&result).contains("simulated failure"));
    assert_eq!(home.run_json(&["info"]).1["schema_version"], 2);
    assert_eq!(home.run_json(&["show", "example-review"]).1, example());
    home.open().execute_batch("DROP TRIGGER fail_insert").unwrap();
    save(&home, &doc);
    assert_eq!(home.run_json(&["ready", "example-review"]).1["revision"], 2);
}

#[test]
fn dependencies_roundtrip_and_ready_is_read_only() {
    let home = Home::new("ready");
    let id = "example-review";
    assert_eq!(home.run(&["ready", id], None).status.code(), Some(2));
    assert!(!home.db().exists());
    save(&home, &example());
    assert_eq!(home.run_json(&["ready", id]).1["ready"].as_array().unwrap().len(), 2);
    assert_eq!(home.run_json(&["info"]).1["schema_version"], 2);

    let ops = json!([
        {"op":"todo.set","id":"todo-2","depends_on":["todo-1","mail"]},
        {"op":"todo.add","id":"mail","action":"check mail","acceptance":"sent",
         "depends_on":["todo-1"],"status":"blocked","note":"offline"}
    ]);
    let patch = home.run_json(&["patch", id, "--expect-revision", "1", "--ops", &ops.to_string()]).1;
    assert!(patch["change"].as_str().unwrap().contains("dependencies edited: todo-2"));
    assert_eq!(home.run_json(&["info"]).1["schema_version"], 3);
    assert_eq!(home.run_json(&["upgrade-db"]).1["schema_version"], 3);
    assert_eq!(home.run_json(&["show", id, "--revision", "1"]).1, example());
    let current = home.run_json(&["show", id]).1;
    assert_eq!(current["todos"][3]["depends_on"], json!(["todo-1"]));
    assert_eq!(current, home.run_json(&["show", id, "--revision", "2"]).1);
    let view = home.run_json(&["ready", id]).1;
    assert_eq!(view["revision"], 2);
    assert_eq!(view["ready"].as_array().unwrap().len(), 1);
    assert_eq!(view["ready"][0]["id"], "todo-3");
    assert_eq!(view["running"][0]["id"], "todo-1");
    assert_eq!(view["waiting"][0]["waiting_for"], json!(["todo-1","mail"]));
    assert_eq!(view["blocked"][0]["note"], "offline");
    assert!(stdout(&home.run(&["ready", id], None)).contains("waiting for todo-1, mail"));

    let ops = json!([
        {"op":"todo.set","id":"mail","status":"completed","note":"sent"},
        {"op":"todo.set","id":"todo-1","status":"completed","note":"checked"}
    ]);
    home.run_json(&["patch", id, "--expect-revision", "2", "--ops", &ops.to_string()]);
    let view = home.run_json(&["ready", id]).1;
    assert_eq!(view["ready"][0]["id"], "todo-2");
    assert_eq!(view["waiting"], json!([]));
    let mut stale = home.run_json(&["show", id]).1;
    stale["next_action"] = json!("todo-1");
    let result = home.run(&["validate", "--doc"], Some(&stale.to_string()));
    assert!(result.status.success() && stderr(&result).contains("next_action names a finished todo"));
    let clear = r#"[{"op":"todo.set","id":"todo-2","depends_on":[]}]"#;
    home.run_json(&["patch", id, "--expect-revision", "3", "--ops", clear]);
    assert!(home.run_json(&["show", id]).1["todos"][1].get("depends_on").is_none());
    let mut cancelled = example();
    cancelled["status"] = json!("cancelled");
    cancelled["next_action"] = Value::Null;
    save(&home, &cancelled);
    let view = home.run_json(&["ready", id]).1;
    assert_eq!(view["ready"], json!([]));
    assert_eq!(view["running"], json!([]));
}

#[test]
fn dependency_validation_is_atomic_and_reopening_checks_descendants() {
    let home = Home::new("graph");
    let id = "example-review";
    let mut doc = example();
    doc["todos"][1]["depends_on"] = json!(["todo-1"]);
    doc["todos"][2]["depends_on"] = json!(["todo-2"]);
    for (index, deps, reason) in [
        (0, json!(["missing"]), "unknown dependency"),
        (0, json!(["todo-1"]), "itself"),
        (1, json!(["todo-1","todo-1"]), "duplicate dependency"),
        (0, json!(["todo-3"]), "cycle"),
        (0, Value::Null, "invalid type"),
    ] {
        let mut bad = doc.clone();
        bad["todos"][index]["depends_on"] = deps;
        let result = home.run(&["save"], Some(&bad.to_string()));
        assert_eq!(result.status.code(), Some(1));
        assert!(stderr(&result).contains(reason), "{}", stderr(&result));
    }
    assert!(!home.db().exists());
    doc["todos"][0]["status"] = json!("skipped");
    doc["todos"][0]["note"] = json!("no longer needed");
    save(&home, &doc);
    assert_eq!(home.run_json(&["ready", id]).1["ready"], json!([]));
    for op in [
        json!({"op":"todo.set","id":"todo-2","status":"running"}),
        json!({"op":"todo.set","id":"todo-2","depends_on":null}),
    ] {
        let result = home.run(&["patch", id, "--expect-revision", "1", "--ops", &json!([op]).to_string()], None);
        assert_eq!(result.status.code(), Some(1));
    }
    assert_eq!(home.run_json(&["ready", id]).1["revision"], 1);
    save(&home, &completed(doc));
    let mut ops = json!([
        {"op":"workflow.status","value":"running"},
        {"op":"next_action","value":"todo-1"},
        {"op":"todo.set","id":"todo-1","status":"pending"}
    ]);
    let result = home.run(&["patch", id, "--expect-revision", "2", "--ops", &ops.to_string()], None);
    assert_eq!(result.status.code(), Some(1));
    assert!(stderr(&result).contains("todo-2, todo-3"));
    for task in ["todo-2", "todo-3"] {
        ops.as_array_mut().unwrap().push(json!({"op":"todo.set","id":task,"status":"pending"}));
    }
    home.run_json(&["patch", id, "--expect-revision", "2", "--ops", &ops.to_string()]);
    assert_eq!(home.run_json(&["ready", id]).1["ready"][0]["id"], "todo-1");
}

#[test]
fn unknown_schema_versions_are_reported_not_touched() {
    let home = Home::new("versions");
    build_v1(&home);
    let conn = home.open();
    conn.pragma_update(None, "user_version", 4).unwrap();
    drop(conn);

    let (_, info) = home.run_json(&["info"]);
    assert_eq!(info["schema_version"], 4);
    assert_eq!(info["counts"]["revisions"], Value::Null);

    let save = home.run(&["save"], Some(&example().to_string()));
    assert_eq!(save.status.code(), Some(4), "{}", stderr(&save));
    assert!(stderr(&save).contains("unsupported checkpoint version 4"));
    for args in [vec!["search", "x"], vec!["upgrade-db"]] {
        let output = home.run(&args, None);
        assert_eq!(output.status.code(), Some(4), "{args:?}");
        assert!(stderr(&output).contains("unsupported checkpoint version 4"), "{args:?}");
    }
    let conn = home.open();
    assert_eq!(
        conn.query_row("PRAGMA user_version", [], |row| row.get::<_, i64>(0)).unwrap(),
        4
    );
}

#[test]
fn reindex_rebuilds_derived_data_from_revisions() {
    let home = Home::new("reindex");
    let mut second = zh_document("zh", "/work/a");
    save(&home, &second);
    second["todos"][0]["note"] = json!("second revision marker");
    save(&home, &second);

    // Remove revision 2 from the index without touching the revision itself.
    let conn = home.open();
    let text: String = conn
        .query_row("SELECT search_text FROM workflow_revision WHERE revision = 2", [], |row| row.get(0))
        .unwrap();
    conn.execute(
        "INSERT INTO workflow_revision_fts(workflow_revision_fts, rowid, search_text) VALUES ('delete', 2, ?1)",
        [text],
    )
    .unwrap();
    drop(conn);
    assert_eq!(home.run_json(&["search", "second revision marker"]).1, json!([]));

    let (_, outcome) = home.run_json(&["reindex"]);
    assert_eq!(outcome, json!({"revisions": 2, "transitions": 1}));

    let (_, hits) = home.run_json(&["search", "second revision marker"]);
    assert_eq!(hits[0]["revision"], 2);
    assert!(hits[0]["snippet"].as_str().unwrap().contains("[second revision marker]"));

    let conn = home.open();
    conn.execute_batch("INSERT INTO workflow_revision_fts(workflow_revision_fts) VALUES ('integrity-check')")
        .unwrap();
    // Reindexing is idempotent for the transitions.
    drop(conn);
    home.run(&["reindex"], None);
    let conn = home.open();
    assert_eq!(count(&conn, "SELECT count(*) FROM todo_transition"), 1);
    assert_eq!(stdout(&home.run(&["validate", "zh"], None)).trim(), "Valid checkpoint");
}

#[test]
fn prune_keeps_the_newest_revisions_and_all_transitions() {
    let home = Home::new("prune");
    let mut document = completed(example());
    for second in 1..=4 {
        document["updated_at"] = json!(format!("2026-11-13T00:00:0{second}Z"));
        save(&home, &document);
    }
    let mut running = example();
    running["workflow_id"] = json!("running-one");
    save(&home, &running);
    save(&home, &running);

    let pruned = home.run(&["prune", "--keep-last", "2"], None);
    assert_eq!(pruned.status.code(), Some(0), "{}", stderr(&pruned));
    assert_eq!(stdout(&pruned).trim(), "deleted 2 revision(s)");

    let (_, history) = home.run_json(&["history", "example-review"]);
    let revisions: Vec<i64> = history.as_array().unwrap().iter().map(|meta| meta["revision"].as_i64().unwrap()).collect();
    assert_eq!(revisions, [3, 4]);
    assert_eq!(home.run_json(&["show", "example-review"]).1, document);
    assert_eq!(stdout(&home.run(&["validate", "example-review"], None)).trim(), "Valid checkpoint");

    let conn = home.open();
    // Revision 1 of each workflow adds its three todos; later revisions change no status.
    assert_eq!(count(&conn, "SELECT count(*) FROM todo_transition"), 6);
    drop(conn);

    // The running workflow keeps all of its revisions, and pruning again removes nothing.
    home.run(&["prune", "--keep-last", "2"], None);
    assert_eq!(home.run_json(&["history", "running-one"]).1.as_array().unwrap().len(), 2);
    assert_eq!(home.run_json(&["history", "example-review"]).1.as_array().unwrap().len(), 2);

    // Reindexing rebuilds transitions from the surviving revisions and leaves the
    // compact history of pruned revisions in place.
    home.run(&["reindex"], None);
    let conn = home.open();
    assert_eq!(count(&conn, "SELECT count(*) FROM todo_transition"), 6);
    drop(conn);

    let invalid = home.run(&["prune", "--keep-last", "0"], None);
    assert_eq!(invalid.status.code(), Some(1));
}

#[test]
fn expect_revision_refuses_stale_writers() {
    let home = Home::new("expect");
    let document = example();
    let created = home.run(&["save", "--expect-revision", "0"], Some(&document.to_string()));
    assert_eq!(created.status.code(), Some(0), "{}", stderr(&created));
    let stale_zero = home.run(&["save", "--expect-revision", "0"], Some(&document.to_string()));
    assert_eq!(stale_zero.status.code(), Some(3));
    let ahead = home.run(&["save", "--expect-revision", "9"], Some(&document.to_string()));
    assert_eq!(ahead.status.code(), Some(3));

    let mut left = document.clone();
    left["goal"] = json!("left writer wins?");
    let mut right = document.clone();
    right["goal"] = json!("right writer wins?");
    let a = spawn_in(&home.dir, &["save", "--expect-revision", "1"], Some(&left.to_string()));
    let b = spawn_in(&home.dir, &["save", "--expect-revision", "1"], Some(&right.to_string()));
    let mut codes = vec![
        a.wait_with_output().unwrap().status.code().unwrap(),
        b.wait_with_output().unwrap().status.code().unwrap(),
    ];
    codes.sort();
    assert_eq!(codes, [0, 3], "exactly one writer may succeed");

    let (_, shown) = home.run_json(&["show", "example-review"]);
    assert!(shown["goal"] == left["goal"] || shown["goal"] == right["goal"]);
    let (_, history) = home.run_json(&["history", "example-review"]);
    assert_eq!(history.as_array().unwrap().len(), 2);
}

#[test]
fn typed_model_matches_the_documented_schema() {
    let schema: Value = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../references/workflow.schema.json"
    )))
    .unwrap();
    let sorted = |items: Vec<String>| {
        let mut items = items;
        items.sort();
        items
    };
    let strings = |value: &Value| -> Vec<String> {
        value.as_array().unwrap().iter().map(|item| item.as_str().unwrap().to_string()).collect()
    };
    let keys = |value: &Value| -> Vec<String> {
        value.as_object().unwrap().keys().cloned().collect()
    };

    let fields = sorted(strings(&schema["required"]));
    assert_eq!(fields, sorted(keys(&schema["properties"])));
    assert_eq!(schema["additionalProperties"], false);
    assert_eq!(schema["properties"]["status"]["enum"], json!(["running", "blocked", "interrupted", "completed", "cancelled"]));
    assert_eq!(schema["properties"]["todos"]["minItems"], 1);

    let item = &schema["properties"]["todos"]["items"];
    let mut todo_fields = strings(&item["required"]);
    todo_fields.push("depends_on".into());
    assert_eq!(sorted(todo_fields), sorted(keys(&item["properties"])));
    assert_eq!(item["properties"]["depends_on"]["uniqueItems"], true);
    assert_eq!(item["additionalProperties"], false);
    assert_eq!(item["properties"]["status"]["enum"], json!(["pending", "running", "completed", "blocked", "skipped"]));
    for (pointer, minimum) in [
        ("/properties/workflow_id", 1),
        ("/properties/goal", 1),
        ("/properties/workspace", 1),
        ("/properties/baseline/items", 1),
        ("/properties/constraints/items", 1),
        ("/properties/todos/items/properties/id", 1),
        ("/properties/todos/items/properties/action", 1),
        ("/properties/todos/items/properties/acceptance", 1),
    ] {
        assert_eq!(schema.pointer(pointer).unwrap()["minLength"], minimum, "{pointer}");
    }
    for optional in ["/properties/next_action", "/properties/todos/items/properties/note"] {
        assert!(schema.pointer(optional).unwrap().get("minLength").is_none(), "{optional}");
    }

    // Every documented enum value is accepted by the binary, with a shape that
    // satisfies the cross-field rules for that status.
    let home = Home::new("schema");
    for status in ["running", "blocked", "interrupted"] {
        let mut document = example();
        document["status"] = json!(status);
        let output = home.run(&["validate", "--doc"], Some(&document.to_string()));
        assert_eq!(output.status.code(), Some(0), "{status}: {}", stderr(&output));
    }
    let cancelled = completed(example());
    let mut document = cancelled.clone();
    document["status"] = json!("cancelled");
    let output = home.run(&["validate", "--doc"], Some(&document.to_string()));
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    let output = home.run(&["validate", "--doc"], Some(&cancelled.to_string()));
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    for status in ["pending", "skipped", "blocked"] {
        let mut document = example();
        document["todos"][1]["status"] = json!(status);
        if status != "pending" {
            document["todos"][1]["note"] = json!("reason");
        }
        let output = home.run(&["validate", "--doc"], Some(&document.to_string()));
        assert_eq!(output.status.code(), Some(0), "{status}: {}", stderr(&output));
    }
}

#[test]
fn upgrade_db_initializes_an_empty_database() {
    let home = Home::new("upgrade-empty");
    let upgraded = home.run(&["upgrade-db", "--format", "json"], None);
    assert_eq!(upgraded.status.code(), Some(0), "{}", stderr(&upgraded));
    let report: Value = serde_json::from_slice(&upgraded.stdout).unwrap();
    assert_eq!(report["result"], "initialized");
    assert_eq!(report["journal_mode"], "wal");
    assert_eq!(report["backup"], Value::Null);
    let (_, info) = home.run_json(&["info"]);
    assert_eq!(info["schema_version"], 2);
    assert_eq!(info["counts"]["workflows"], 0);
    // The initialized database is a normal v2 store.
    save(&home, &example());
    assert_eq!(home.run_json(&["show", "example-review"]).1, example());
}

fn list_ids(home: &Home, args: &[&str]) -> (Vec<String>, i64) {
    let mut full: Vec<&str> = args.to_vec();
    full.extend(["--format", "json"]);
    let output = home.run(&full, None);
    assert_eq!(output.status.code(), Some(0), "list {args:?}: {}", stderr(&output));
    let value: Value = serde_json::from_slice(&output.stdout).unwrap();
    let listed = value["checkpoints"].as_array().cloned().unwrap_or_default();
    (
        ids(&Value::Array(listed)),
        value["omitted"].as_i64().unwrap(),
    )
}

#[test]
fn patch_applies_operations_as_one_revision() {
    let home = Home::new("patch");
    save(&home, &example());
    let ops = r#"[
        {"op":"todo.set","id":"todo-2","status":"completed","note":"cargo test: 37 passed"},
        {"op":"todo.set","id":"todo-3","acceptance":"Findings name the check that ran"},
        {"op":"todo.add","id":"todo-4","action":"Re-run the checks after resuming","acceptance":"All checks pass","after":"todo-1"},
        {"op":"next_action","value":"todo-3"},
        {"op":"workflow.status","value":"blocked"}
    ]"#;
    let patched = home.run(
        &["patch", "example-review", "--expect-revision", "1", "--ops", ops, "--format", "json"],
        None,
    );
    assert_eq!(patched.status.code(), Some(0), "{}", stderr(&patched));
    let report: Value = serde_json::from_slice(&patched.stdout).unwrap();
    assert_eq!(report["revision"], 2);
    let change = report["change"].as_str().unwrap();
    for fragment in [
        "workflow running->blocked",
        "next_action changed",
        "+1 todo(s): todo-4",
        "status: todo-2 pending->completed",
        "acceptance edited: todo-3",
    ] {
        assert!(change.contains(fragment), "{change} lacks {fragment}");
    }
    let saved_at = report["saved_at"].as_str().unwrap().to_string();

    let shown = home.run_json(&["show", "example-review"]).1;
    let order: Vec<&str> = shown["todos"]
        .as_array()
        .unwrap()
        .iter()
        .map(|todo| todo["id"].as_str().unwrap())
        .collect();
    assert_eq!(order, ["todo-1", "todo-4", "todo-2", "todo-3"]);
    assert_eq!(shown["status"], "blocked");
    assert_eq!(shown["next_action"], "todo-3");
    assert_eq!(shown["updated_at"], saved_at);
    for todo in shown["todos"].as_array().unwrap() {
        // Only the todos the operations touched get a new time.
        let expected = if todo["id"] == "todo-1" { "2026-11-13T00:00:00Z" } else { saved_at.as_str() };
        assert_eq!(todo["updated_at"], expected, "{}", todo["id"]);
    }
    assert_eq!(shown["todos"][2]["note"], "cargo test: 37 passed");
    assert_eq!(shown["todos"][3]["acceptance"], "Findings name the check that ran");

    let conn = home.open();
    let transitions: Vec<(String, Option<String>, String)> = conn
        .prepare("SELECT todo_id, from_status, to_status FROM todo_transition WHERE revision = 2 ORDER BY todo_id")
        .unwrap()
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    assert_eq!(
        transitions,
        [
            ("todo-2".to_string(), Some("pending".to_string()), "completed".to_string()),
            ("todo-4".to_string(), None, "pending".to_string()),
        ]
    );
    drop(conn);
    assert_eq!(stdout(&home.run(&["validate", "example-review"], None)).trim(), "Valid checkpoint");

    // Operations can come from a file, or from stdin.
    let file = home.dir.join("ops.json");
    std::fs::write(&file, r#"[{"op":"todo.set","id":"todo-1","status":"completed","note":"callers read"}]"#).unwrap();
    let second = home.run(
        &["patch", "example-review", "--expect-revision", "2", "--ops", &format!("@{}", file.display()), "--format", "json"],
        None,
    );
    assert_eq!(second.status.code(), Some(0), "{}", stderr(&second));
    assert_eq!(serde_json::from_slice::<Value>(&second.stdout).unwrap()["revision"], 3);

    // A result that breaks a rule is refused whole; nothing is written.
    let refused = home.run(
        &["patch", "example-review", "--expect-revision", "3", "--ops", "-"],
        Some(r#"[{"op":"todo.set","id":"todo-1","note":null}]"#),
    );
    assert_eq!(refused.status.code(), Some(1));
    assert!(stderr(&refused).contains("completed/skipped/blocked todo needs a result or reason"));
    assert_eq!(home.run_json(&["show", "example-review"]).1["todos"][0]["note"], "callers read");

    let third = home.run(
        &["patch", "example-review", "--expect-revision", "3", "--ops", "-"],
        Some(r#"[{"op":"todo.set","id":"todo-1","note":null,"status":"pending"},{"op":"workflow.status","value":"running"}]"#),
    );
    assert_eq!(third.status.code(), Some(0), "{}", stderr(&third));
    let shown = home.run_json(&["show", "example-review"]).1;
    assert_eq!(shown["todos"][0]["note"], Value::Null);
    assert_eq!(shown["todos"][0]["status"], "pending");
    assert_eq!(home.run_json(&["history", "example-review"]).1.as_array().unwrap().len(), 4);
}

#[test]
fn patch_refuses_stale_revisions_and_bad_operations() {
    let home = Home::new("patch-refuse");
    save(&home, &example());
    let good = r#"[{"op":"todo.set","id":"todo-1","note":"x"}]"#;
    let unchanged = || home.run_json(&["show", "example-review"]).1 == example();

    let missing_flag = home.run(&["patch", "example-review", "--ops", good], None);
    assert_eq!(missing_flag.status.code(), Some(1));
    let negative = home.run(&["patch", "example-review", "--expect-revision", "-1", "--ops", good], None);
    assert_eq!(negative.status.code(), Some(1));
    for stale in ["0", "7"] {
        let output = home.run(&["patch", "example-review", "--expect-revision", stale, "--ops", good], None);
        assert_eq!(output.status.code(), Some(3), "expected revision {stale}: {}", stderr(&output));
    }

    let missing_todo_ops = r#"[{"op":"todo.set","id":"nope","status":"skipped"}]"#;
    let stale = home.run(
        &["patch", "example-review", "--expect-revision", "2", "--ops", missing_todo_ops],
        None,
    );
    assert_eq!(stale.status.code(), Some(3), "{}", stderr(&stale));
    let missing_todo = home.run(&["patch", "example-review", "--expect-revision", "1", "--ops", missing_todo_ops], None);
    assert_eq!(missing_todo.status.code(), Some(2));
    assert!(stderr(&missing_todo).contains("No todo nope in workflow example-review"));
    let bad_anchor = home.run(&["patch", "example-review", "--expect-revision", "1", "--ops", r#"[{"op":"todo.add","id":"t9","action":"a","acceptance":"b","after":"nope"}]"#], None);
    assert_eq!(bad_anchor.status.code(), Some(2));

    for (ops, fragment) in [
        (r#"[{"op":"todo.add","id":"todo-1","action":"a","acceptance":"b"}]"#, "already exists"),
        (r#"[{"op":"todo.rename","id":"todo-1"}]"#, "unknown op"),
        (r#"[{"op":"todo.set","id":"todo-1","notes":"x"}]"#, "unknown field"),
        (r#"[{"op":"todo.set","id":"todo-1"}]"#, "nothing to change"),
        (
            r#"[{"op":"next_action","value":null},{"op":"workflow.status","value":"completed"}]"#,
            "completed workflow has unresolved todos",
        ),
        ("not json", "not a JSON array"),
    ] {
        let output = home.run(&["patch", "example-review", "--expect-revision", "1", "--ops", ops], None);
        assert_eq!(output.status.code(), Some(1), "{ops}");
        assert!(stderr(&output).contains(fragment), "{ops}: {}", stderr(&output));
    }
    let missing_file = home.run(&["patch", "example-review", "--expect-revision", "1", "--ops", "@/nonexistent/ops.json"], None);
    assert_eq!(missing_file.status.code(), Some(1));
    let unknown_workflow = home.run(&["patch", "nope", "--expect-revision", "0", "--ops", good], None);
    assert_eq!(unknown_workflow.status.code(), Some(2));
    assert!(stderr(&unknown_workflow).contains("No workflow nope"));

    assert!(unchanged(), "a refused patch must leave the checkpoint alone");
    assert_eq!(home.run_json(&["history", "example-review"]).1.as_array().unwrap().len(), 1);

    let mut next = example();
    next["todos"].as_array_mut().unwrap().remove(0);
    save(&home, &next);
    let removed = r#"[{"op":"todo.set","id":"todo-1","note":"old update"}]"#;
    let stale = home.run(
        &["patch", "example-review", "--expect-revision", "1", "--ops", removed],
        None,
    );
    assert_eq!(stale.status.code(), Some(3), "{}", stderr(&stale));
    assert_eq!(home.run_json(&["show", "example-review"]).1, next);
}

#[test]
fn list_orders_by_save_and_filters_on_instants() {
    let home = Home::new("list");
    // Text order of updated_at differs from instant order: west reads 20:00 but
    // is 04:00Z, east reads 10:00 but is 02:00Z.
    let mut west = example();
    west["workflow_id"] = json!("west");
    west["workspace"] = json!("/w");
    west["updated_at"] = json!("2026-12-09T20:00:00-08:00");
    let mut east = example();
    east["workflow_id"] = json!("east");
    east["workspace"] = json!("/e");
    east["status"] = json!("blocked");
    east["updated_at"] = json!("2026-12-10T10:00:00+08:00");
    let mut zh = zh_document("zh", "/e");
    zh["created_at"] = json!("2026-12-06T08:00:00+08:00");
    zh["updated_at"] = json!("2026-12-06T09:52:17.464Z");
    for document in [&west, &east, &zh] {
        save(&home, document);
    }

    assert_eq!(list_ids(&home, &["list"]), (vec!["zh".to_string(), "east".to_string(), "west".to_string()], 0));
    assert_eq!(list_ids(&home, &["list", "--status", "blocked"]).0, ["east"]);
    assert_eq!(list_ids(&home, &["list", "--workspace", "/e"]).0, ["zh", "east"]);
    assert_eq!(list_ids(&home, &["list", "--skill", "dao"]).0.len(), 3);
    assert_eq!(list_ids(&home, &["list", "--skill", "other"]).0, Vec::<String>::new());
    assert_eq!(list_ids(&home, &["list", "--limit", "2"]), (vec!["zh".to_string(), "east".to_string()], 1));
    // 03:00Z keeps west (04:00Z) and drops east (02:00Z), whatever the text says.
    assert_eq!(list_ids(&home, &["list", "--since", "2026-12-10T03:00:00Z"]).0, ["west"]);
    assert_eq!(list_ids(&home, &["list", "--since", "2026-12-10"]).0, ["east", "west"]);
    for args in [vec!["list", "--since", "yesterday"], vec!["list", "--limit", "0"]] {
        let output = home.run(&args, None);
        assert_eq!(output.status.code(), Some(1), "{args:?}");
    }

    let text = stdout(&home.run(&["list", "--limit", "1"], None));
    let mut lines = text.lines();
    assert!(lines.next().unwrap().starts_with("zh  completed  r1  2026-12-06T09:52:17.464Z  "), "{text}");
    assert_eq!(lines.next(), Some("… 2 more; raise --limit to see them"));

    let output = home.run(&["list", "--workspace", "/e", "--format", "json"], None);
    let value: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(
        value["checkpoints"][1],
        json!({
            "workflow_id": "east",
            "status": "blocked",
            "revision": 1,
            "updated_at": "2026-12-10T10:00:00+08:00",
            "goal": example()["goal"],
            "next_action": example()["next_action"],
        })
    );
}

#[test]
fn since_reads_legacy_offsets_as_instants_in_list_and_search() {
    let home = Home::new("since");
    build_v1(&home);
    let upgraded = home.run(&["upgrade-db", "--no-backup"], None);
    assert_eq!(upgraded.status.code(), Some(0), "{}", stderr(&upgraded));
    // w1 was saved at 2026-12-06T09:52:17+0800 (01:52Z); w2 at 2026-12-10T02:00:00.464Z.

    assert_eq!(list_ids(&home, &["list"]).0, ["w2", "w1"]);
    assert_eq!(list_ids(&home, &["list", "--since", "2026-12-08"]).0, ["w2"]);
    // Text puts w1 at 09:52 on the 6th, after 02:00Z; its instant is before.
    assert_eq!(list_ids(&home, &["list", "--since", "2026-12-06T02:00:00Z"]).0, ["w2"]);
    assert_eq!(list_ids(&home, &["list", "--since", "2026-12-06T01:00:00+0800"]).0.len(), 2);

    // A one-character query is a plain match for both; ties go to the newer save.
    let (_, hits) = home.run_json(&["search", "e"]);
    assert_eq!(ids(&hits), ["w2", "w1"]);
    let (_, hits) = home.run_json(&["search", "e", "--since", "2026-12-08"]);
    assert_eq!(ids(&hits), ["w2"]);
    let (_, hits) = home.run_json(&["search", "e", "--since", "2026-12-06T02:00:00Z"]);
    assert_eq!(ids(&hits), ["w2"]);
    let (_, hits) = home.run_json(&["search", "review", "--since", "2026-12-08"]);
    assert_eq!(hits, json!([]));
    let bad = home.run(&["search", "e", "--since", "soon"], None);
    assert_eq!(bad.status.code(), Some(1));
}

/// A saved_at some distance from now, written the way the CLI writes time.
fn ago(home_offset: &str, hours: i64) -> String {
    use time::format_description::well_known::Rfc3339;
    use time::OffsetDateTime;
    let instant = OffsetDateTime::now_utc() - time::Duration::hours(hours);
    let offset = time::UtcOffset::from_hms(8, 0, 0).unwrap();
    let text = instant.to_offset(offset).format(&Rfc3339).unwrap();
    if home_offset == "+0800" {
        text.replace("+08:00", "+0800")
    } else {
        text
    }
}

#[test]
fn prune_older_than_removes_only_revisions_beyond_the_window() {
    let home = Home::new("prune-window");
    let mut document = completed(example());
    let mut documents = Vec::new();
    for second in 1..=3 {
        document["updated_at"] = json!(format!("2026-11-13T00:00:0{second}Z"));
        documents.push(document.clone());
        save(&home, &document);
    }
    // Re-date the older two by hand; the newest was saved a moment ago. The
    // offsets are the forms found in legacy checkpoints.
    let conn = home.open();
    conn.execute("UPDATE workflow_revision SET saved_at = ?1 WHERE revision = 1", [ago("+0800", 72)]).unwrap();
    conn.execute("UPDATE workflow_revision SET saved_at = ?1 WHERE revision = 2", [ago("+08:00", 2)]).unwrap();
    drop(conn);

    let pruned = home.run(&["prune", "--older-than", "1d"], None);
    assert_eq!(pruned.status.code(), Some(0), "{}", stderr(&pruned));
    assert_eq!(stdout(&pruned).trim(), "deleted 1 revision(s)");
    assert_eq!(home.run_json(&["history", "example-review"]).1.as_array().unwrap().len(), 2);
    assert_eq!(home.run_json(&["show", "example-review", "--revision", "2"]).1, documents[1]);

    home.run(&["prune", "--older-than", "1h"], None);
    assert_eq!(home.run_json(&["history", "example-review"]).1.as_array().unwrap().len(), 1);
    assert_eq!(stdout(&home.run(&["prune", "--older-than", "1d"], None)).trim(), "deleted 0 revision(s)");
    assert_eq!(stdout(&home.run(&["prune", "--keep-last", "1", "--older-than", "1w"], None)).trim(), "deleted 0 revision(s)");

    // A revision whose time cannot be read is never deleted.
    save(&home, &document);
    let conn = home.open();
    conn.execute("UPDATE workflow_revision SET saved_at = 'not a timestamp' WHERE revision = 3", []).unwrap();
    drop(conn);
    let kept = home.run(&["prune", "--older-than", "1h"], None);
    assert_eq!(kept.status.code(), Some(0), "{}", stderr(&kept));
    assert!(stderr(&kept).contains("no recognizable timestamp"), "{}", stderr(&kept));
    assert_eq!(stdout(&kept).trim(), "deleted 0 revision(s)");
    assert_eq!(home.run_json(&["history", "example-review"]).1.as_array().unwrap().len(), 2);

    for args in [vec!["prune"], vec!["prune", "--older-than", "30"], vec!["prune", "--older-than", "0d"], vec!["prune", "--keep-last", "0"]] {
        let output = home.run(&args, None);
        assert_eq!(output.status.code(), Some(1), "{args:?}");
    }
}

#[test]
fn renamed_skill_finds_old_store_only_when_new_store_is_absent() {
    let home = Home::new("rename");
    let old = home.dir.join("impy/state");
    let new = home.dir.join("dao/state");
    let binary = home.dir.join("dao/bin/impy");
    std::fs::create_dir_all(binary.parent().unwrap()).unwrap();
    std::fs::copy(env!("CARGO_BIN_EXE_impy"), &binary).unwrap();
    let locate = || {
        Command::new(&binary)
            .env_remove("IMPY_STATE_DIR")
            .args(["find", "/absolute/path/to/project", "--format", "json"])
            .output()
            .unwrap()
    };
    assert!(run_in(&old, &["save"], Some(&example().to_string())).status.success());
    let found = locate();
    assert!(found.status.success(), "{}", stderr(&found));
    assert_eq!(stdout(&found).trim(), r#"["example-review"]"#);
    assert!(stderr(&found).contains("IMPY_STATE_DIR"));
    let patch = Command::new(&binary)
        .env_remove("IMPY_STATE_DIR")
        .args(["patch", "example-review", "--expect-revision", "1", "--ops",
            r#"[{"op":"todo.set","id":"todo-1","note":"reviewed"}]"#])
        .output()
        .unwrap();
    assert!(patch.status.success(), "{}", stderr(&patch));
    let check = run_in(&old, &["validate", "example-review", "--format", "json"], None);
    assert_eq!(serde_json::from_slice::<Value>(&check.stdout).unwrap()["revision"], 2);
    assert!(!new.exists());
    assert!(Command::new(&binary).env("IMPY_STATE_DIR", &new)
        .arg("upgrade-db").output().unwrap().status.success());
    let current = locate();
    assert!(current.status.success());
    assert_eq!(stdout(&current).trim(), "[]");
    assert!(stderr(&current).is_empty());
}

/// The packaged binary finds its store inside the skill, not in `$HOME`.
#[test]
fn the_packaged_binary_stores_state_inside_the_skill() {
    let packaged = Path::new(env!("CARGO_MANIFEST_DIR")).join("../bin/impy");
    assert!(packaged.is_file(), "bin/impy must exist; run make -C cli build");
    let home = Home::new("packaged");
    let root = std::fs::canonicalize(&home.dir).unwrap().join("dao");
    std::fs::create_dir_all(root.join("bin")).unwrap();
    std::fs::copy(packaged, root.join("bin/impy")).unwrap();
    let output = Command::new(root.join("bin/impy"))
        .args(["info", "--format", "json"])
        .env_remove("IMPY_STATE_DIR")
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    let info: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(
        info["path"],
        json!(root.join("state/workflow.sqlite3").to_str().unwrap())
    );
}

/// A binary that is not packaged under `bin/` has no skill root to derive, and
/// refuses to guess where the store lives.
#[test]
fn a_binary_outside_bin_refuses_to_guess_the_store() {
    let built = Path::new(env!("CARGO_BIN_EXE_impy"));
    let in_bin = built
        .parent()
        .and_then(|parent| parent.file_name())
        .and_then(|name| name.to_str())
        == Some("bin");
    if in_bin {
        return; // this build happens to sit in a `bin` directory; there is nothing to refuse
    }
    let output = Command::new(built)
        .args(["info"])
        .env_remove("IMPY_STATE_DIR")
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(5), "{}", stderr(&output));
    assert!(stderr(&output).contains("IMPY_STATE_DIR"), "{}", stderr(&output));
}

#[test]
fn skipped_acceptance_is_visible_on_completion() {
    let home = Home::new("closure");
    let mut doc = completed(example());
    let id = doc["workflow_id"].as_str().unwrap().to_owned();
    save(&home, &doc);
    let (_, report) = home.run_json(&["validate", &id]);
    assert!(!report["warnings"].to_string().contains("skipped"));

    let ops = json!([{"op":"todo.set","id":"todo-2","status":"skipped","note":"replaced"}]);
    let patch = home.run(&["patch", &id, "--expect-revision", "1", "--ops", &ops.to_string()], None);
    assert_eq!(patch.status.code(), Some(0), "{}", stderr(&patch));
    assert!(stderr(&patch).contains("1 skipped"));
    let (_, report) = home.run_json(&["validate", &id]);
    assert!(report["warnings"].to_string().contains("1 skipped"));

    for item in doc["todos"].as_array_mut().unwrap() {
        item["status"] = json!("skipped");
        item["note"] = json!("service unavailable");
    }
    let output = home.run(&["save"], Some(&doc.to_string()));
    assert_eq!(output.status.code(), Some(0));
    assert!(stderr(&output).contains("all todos skipped"));
    let (_, report) = home.run_json(&["validate", &id]);
    assert!(report["warnings"].to_string().contains("all todos skipped"));
    doc["todos"][0]["status"] = json!("blocked");
    let output = home.run(&["validate", "--doc"], Some(&doc.to_string()));
    assert_eq!(output.status.code(), Some(1));
    assert!(stderr(&output).contains("unresolved todos"));
}
