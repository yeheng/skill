//! The skill text itself. The first two tests carry over what the Python suite
//! asserted about SKILL.md and the guides; the others pin the switch to the Rust
//! checkpoint store.

use std::path::{Path, PathBuf};
use std::process::Command;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("cli/ sits inside the skill")
        .to_path_buf()
}

fn read(relative: &str) -> String {
    std::fs::read_to_string(root().join(relative)).unwrap_or_else(|error| panic!("{relative}: {error}"))
}

/// Link targets of the form [text](target), which is all these guides use.
fn links(markdown: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut rest = markdown;
    while let Some(at) = rest.find("](") {
        let after = &rest[at + 2..];
        let Some(end) = after.find(')') else { break };
        found.push(after[..end].to_string());
        rest = &after[end + 1..];
    }
    found
}

/// Collects every *.py file and every __pycache__ directory under `directory`.
fn python_leftovers(directory: &Path, skip: &[&str], files: &mut Vec<PathBuf>, caches: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(directory).expect("readable directory").flatten() {
        let path = entry.path();
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        if path.is_dir() {
            if name == "__pycache__" {
                caches.push(path.clone());
            }
            if !skip.contains(&name.as_str()) {
                python_leftovers(&path, skip, files, caches);
            }
        } else if path.extension().is_some_and(|extension| extension == "py") {
            files.push(path.clone());
        }
    }
}

#[test]
fn description_exclusions_gotchas_and_analysis_output() {
    let skill = read("SKILL.md");
    let front_matter = skill.split("---").nth(1).expect("SKILL.md has front matter");
    assert!(front_matter.lines().any(|line| line == "name: dao"));
    assert!(front_matter.contains("Linus review") && front_matter.contains("无为") && front_matter.contains("有为"));
    assert!(front_matter.contains("未点名"), "the description needs a natural trigger");
    assert!(front_matter.contains("无为而治"), "ordinary phrases must not trigger the skill");
    assert!(
        skill.contains("不是通过")
            && skill.contains("<skill-root>/state/workflow.sqlite3")
            && skill.contains("不编造时间估计")
    );
    for marker in ["角色路由", "简单任务", "保留用户已有的修改", "没有新证据就不继续修改目标"] {
        assert!(skill.contains(marker), "SKILL.md lost {marker}");
    }
    let analysis = read("references/analysis.md");
    for marker in ["[Conclusion]", "[Facts]", "[Inferences]", "[Unknowns]", "Omit empty sections"] {
        assert!(analysis.contains(marker), "analysis.md lost {marker}");
    }
}

#[test]
fn every_relative_link_in_the_skill_resolves() {
    let markdown = |directory: &str| -> Vec<PathBuf> {
        std::fs::read_dir(root().join(directory))
            .unwrap()
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| path.extension().is_some_and(|extension| extension == "md"))
            .collect()
    };
    let mut guides = vec![root().join("SKILL.md")];
    guides.extend(markdown("references"));
    guides.extend(markdown("references/roles"));
    assert!(guides.len() >= 8, "SKILL.md, the four phase guides, sources.md and the two roles");
    for guide in &guides {
        for link in links(&std::fs::read_to_string(guide).unwrap()) {
            if link.starts_with("http") || link.starts_with('#') {
                continue;
            }
            let target = link.split('#').next().unwrap();
            let resolved = guide.parent().unwrap().join(target);
            assert!(resolved.exists(), "{} links to {link}, which does not exist", guide.display());
        }
    }
}

#[test]
fn the_skill_calls_the_rust_store_and_keeps_no_python() {
    let skill = read("SKILL.md");
    assert!(
        skill.contains("<skill-root>/bin/impy guide"),
        "SKILL.md must point at the guide command"
    );
    assert!(
        !root().join("references/workflow.md").exists(),
        "the checkpoint mechanics live in the binary, not in a guide"
    );
    for name in ["analysis.md", "plan.md", "review.md", "implement.md"] {
        assert!(
            root().join("references").join(name).exists(),
            "{name} must stay its own guide"
        );
    }
    for name in ["wuwei.md", "youwei.md"] {
        assert!(
            root().join("references/roles").join(name).exists(),
            "role {name} must exist"
        );
    }

    let guide = Command::new(root().join("bin/impy"))
        .arg("guide")
        .output()
        .unwrap_or_else(|error| panic!("bin/impy must exist; run make -C cli build: {error}"));
    assert!(
        guide.status.success(),
        "impy guide failed: {}",
        String::from_utf8_lossy(&guide.stderr)
    );
    let text = String::from_utf8(guide.stdout).unwrap();
    for needle in [
        "impy save",
        "impy patch",
        "--expect-revision",
        "impy validate",
        "impy show",
        "impy find",
        "impy ready",
        "depends_on",
        "state/workflow.sqlite3",
        "IMPY_STATE_DIR",
        "Exit codes",
    ] {
        assert!(text.contains(needle), "impy guide must name {needle}");
    }

    for (name, document) in [
        ("SKILL.md", &skill),
        ("references/workflow.schema.json", &read("references/workflow.schema.json")),
        ("references/plan.md", &read("references/plan.md")),
        ("references/analysis.md", &read("references/analysis.md")),
        ("references/review.md", &read("references/review.md")),
        ("references/implement.md", &read("references/implement.md")),
        ("references/sources.md", &read("references/sources.md")),
        ("references/roles/wuwei.md", &read("references/roles/wuwei.md")),
        ("references/roles/youwei.md", &read("references/roles/youwei.md")),
    ] {
        assert!(
            !document.contains("workflow.py")
                && !document.contains("python3")
                && !document.contains("workflow.md"),
            "{name} still points at the Python store or the deleted guide"
        );
        assert!(
            !document.contains(".local/state/impy/workflow.sqlite3"),
            "{name} still points at the store in $HOME"
        );
    }
    assert!(!root().join("scripts").exists(), "scripts/ must be gone");

    let mut files = Vec::new();
    let mut caches = Vec::new();
    python_leftovers(&root(), &["target", ".git"], &mut files, &mut caches);
    assert!(caches.is_empty(), "__pycache__ left behind: {caches:?}");
    let stray: Vec<String> = files
        .iter()
        .filter(|path| {
            let relative = path.strip_prefix(root()).unwrap();
            !(relative.starts_with("evals/files") || relative.starts_with("evals/results"))
        })
        .map(|path| path.display().to_string())
        .collect();
    assert!(stray.is_empty(), "unexpected Python in the package: {stray:?}");
}

#[test]
fn the_packaged_binary_is_the_one_this_source_builds() {
    let packaged = root().join("bin/impy");
    let version = Command::new(&packaged)
        .arg("--version")
        .output()
        .unwrap_or_else(|error| panic!("bin/impy must exist; run make -C cli build: {error}"));
    assert!(version.status.success());
    let text = String::from_utf8(version.stdout).unwrap();
    assert!(text.contains(env!("CARGO_PKG_VERSION")), "{text}");

    let built = root().join("cli/target/release/impy");
    assert!(
        built.exists(),
        "cli/target/release/impy is missing, so bin/impy is unverified; run make -C cli test"
    );
    assert_eq!(
        std::fs::read(&packaged).unwrap(),
        std::fs::read(&built).unwrap(),
        "bin/impy differs from cli/target/release/impy; run make -C cli build"
    );
}

#[test]
fn evaluation_routes_and_inputs_are_consistent() {
    use std::collections::HashSet;

    for (path, key) in [("evals/evals.json", "evals"), ("evals/discovery.json", "cases")] {
        let data: serde_json::Value = serde_json::from_str(&read(path)).unwrap();
        if key == "evals" {
            assert_eq!(data["skill_name"], "dao");
        }
        let mut ids = HashSet::new();
        for case in data[key].as_array().unwrap() {
            let id = case["id"].as_str().unwrap();
            assert!(ids.insert(id), "duplicate case {id}");
            let prompt = case["prompt"].as_str().unwrap();
            assert!(!prompt.trim().is_empty(), "{id}");
            if key == "evals" {
                assert!(matches!(case["role"].as_str(), Some("wuwei" | "youwei" | "both")), "{id}");
                if case["role"] == "both" {
                    let prompt = prompt.to_lowercase();
                    assert!(prompt.contains("无为") || prompt.contains("wuwei"), "{id}");
                    assert!(prompt.contains("有为") || prompt.contains("youwei"), "{id}");
                } else if case["role"] == "wuwei" {
                    assert!(
                        ["wuwei", "无为", "linus", "torvalds"].iter()
                            .any(|name| prompt.to_lowercase().contains(name)),
                        "{id} lacks a Wuwei trigger"
                    );
                }
                for file in case["files"].as_array().unwrap() {
                    assert!(root().join(file.as_str().unwrap()).is_file(), "{id}: {file}");
                }
            } else {
                assert_eq!(case["expected_activation"], !case["expected_role"].is_null(), "{id}");
                for guide in case["expected_guides"].as_array().unwrap() {
                    assert!(root().join("references").join(guide.as_str().unwrap()).is_file(), "{id}: {guide}");
                }
            }
        }
    }
}
