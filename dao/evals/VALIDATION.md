# Behavioral Validation

Review the full checkout's `evals/evals.json` when maintaining or evaluating the skill. These development cases tune the rules. Explicit role prompts test role behavior. Unnamed engineering prompts test the default. Each case names its `role`. Consult the saved reports for prior runs and limitations. The `packet-review` case covers the independent review packet. General parallel integration remains uncovered.

## Plan and Extend Cases

- Inspect the requested change, existing cases, and previous results. During an authorized evaluation or skill update, proactively add focused cases for affected behavior or demonstrated coverage gaps; no separate confirmation is needed for local, reversible fixture additions within scope. Ordinary code-review work does not authorize extending or running this suite.
- Start small. Prefer realistic incidents and minimal reproductions over many trivial variants. Cover both desired behavior and plausible mistakes, including correct code that must not be flagged.
- Relevant extensions include surgical fixes preserving unrelated edits, blocked checks reported as incomplete, justified severity, and independent versus coupled parallel tasks. Add only cases relevant to the evaluation; this list is not an obligation to build a large suite.
- Each case in `evals.json` needs a unique ID, a realistic prompt, input paths, and expected outcomes supported by code, tests, or documented requirements. Define base/head roles and necessary caller or production context. Keep conclusions open where requirements are unknown.
- Freeze acceptance checks before scored comparisons. Treat cases used to tune the skill as development cases; keep separate held-out cases for confirmation. Do not weaken expectations merely to make a run pass. Investigate newly discovered facts and document corrections.

## Execute Without Answer Leakage

1. Stage the skill using the package target below and snapshot the inputs. Record the hashes of the entry point, guides and binary alongside model/configuration, tools, permissions and commands. Resolve fixture paths relative to the checkout.
2. Prepare a fresh context and isolated workspace for each trial. In the control arm, use an isolated host profile with Dao unavailable, including from user, project and plugin skill directories. In the treatment arm expose exactly one Dao copy from the staged package. Send identical prompts to both arms. Verify each host's actual skill catalog before running and check the execution trace for unexpected skill loads. Exclude an arm from comparative scoring if its isolation was violated or cannot be verified. Keep runnable snapshots outside directories the host scans for skills.
3. Give executing agents only the task prompt, raw fixtures, base/head mapping, output location, and the staged skill where applicable. Keep rubrics and historical reports outside the execution workspace. Use workspace isolation to enforce this boundary.
4. Preserve reports, available tool traces, final diffs, test outputs, duration, and token usage. Mark unavailable measurements explicitly. Store new run artifacts in a separate workspace outside the skill package; retain existing `results/smoke-1/` as historical evidence only.

Send optional `followups` one at a time after the preceding reply. Preserve context unless `between_turns` specifies an isolated host action. Perform that action outside the agent before sending the follow-up. Never send the action instructions or expectations. Score each turn, compare files to the correct per-turn baseline and inspect stored statuses, notes and fresh evidence in the isolated database. A valid record alone cannot establish acceptance. Mark unavailable observations unmeasured.

## Grade and Iterate

- Check outcomes against evidence, not exact wording or section counts. Measure false positives, missed defects, attribution, scope preservation, severity justification, and truthful closure as relevant to each case. Check the selected role against the case's `role` field; a correct answer under the wrong role is a routing failure.
- Use executable checks for behavior, file preservation, and test outcomes. Use an independent reviewer for semantic judgments; require evidence for each pass/fail and human adjudication for disputed findings. Do not give the reviewer an intended winning arm.
- Review execution traces as well as final answers. Separate environment failures from skill failures; neither justifies a claim that unverified behavior passed.
- Repeat trials before claiming consistency or improvement. A small single-trial suite is a smoke check, not a statistical benchmark. Report per-case results, variability, quality/cost tradeoffs, and untested capabilities.
- Change skill rules based on explicit user requirements, demonstrated failures, or evaluation evidence. Rerun affected cases and relevant regressions after changes; use held-out cases to check generalization. Do not keep adding instructions when a narrower correction suffices.
- Trace a failure to the first missed step. If a guide went unread, check its trigger. Prefer an existing automated check for mechanical errors. Test whether a rule changes behavior before expanding it.

## Discovery and Loading

Use `discovery.json` for selection-stage cases. Submit them as ordinary user requests in the target host, without an explicit skill attachment or the activation expectations. Verify the catalog includes one Dao and capture activation, the selected role and actual reference reads. Each case names `expected_activation`, `expected_role` and `expected_guides`; `expected_role` is null when the skill must not activate and `both` when both roles are requested. Name-only greetings load no guides. Run execution cases separately with raw fixtures. Judge extra guides by the phase that needed them; simple tasks need no phase guide. Report routing errors and unnecessary loading separately from task correctness. Label catalog-only selector runs as simulations. Treat missing activation and read traces as unmeasured.

## Checkpoint Store

Run `workflow-unprompted` and `workflow-discretion` in separate fresh contexts with identical fixtures and permissions. Record guide reads, writes and their timing separately from review accuracy. Only the prompted case asks for a rationale. If there is no write, leave the reason unknown unless stated. Check explicit opt-out with `plan-dependencies` and explicit use with `blocked-closure`.

Use the Rust CLI in `bin/impy` for checkpoint operations, including `impy upgrade-db` for a v1 database and `impy migrate FILE` for a legacy JSON document. The default database is `<skill-root>/state/workflow.sqlite3`. Point `IMPY_STATE_DIR` at an isolated directory during an evaluation.

Run `make -C cli test` to verify the checkpoint store and skill references. This target builds the release binary first, because the skill-text test fails when `cli/target/release/impy` is missing or differs from `bin/impy`. The Rust integration tests exercise the CLI against temporary databases, including a v1 database with known checkpoints. Run `make -C cli build` after changing the CLI source to refresh `bin/impy`. Checkpoint operations and these tests require no Python interpreter. Python files in `evals/files/` and `evals/results/` are simulated project fixtures or historical evaluation artifacts.

From the full checkout, run `make -C cli package PACKAGE_DIR=/absolute/existing-parent/dao` to stage the skill for distribution or evaluation. The destination must be new. The bundled binary targets the build machine's platform and architecture. Build on the intended platform for each distribution. The package contains the entry point, references, native binary and this guide. Keep checkpoint databases, evaluation inputs, rubrics and results in their own locations. Point `IMPY_STATE_DIR` to an absolute, private directory outside the staged package when using it.
