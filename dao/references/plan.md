# Investigation and Planning

Operational detail for planning. Scope, evidence, authorization, the simple-task test, and verification rules live in `SKILL.md`.

- Establish the baseline before editing: record the revision and local changes, or save scoped snapshots outside the deliverable when version control is unavailable.
- Read the entry points, callers, models, tests, and configuration the change touches. State the acceptance check and the signal it should produce.
- State interface details when the work changes an interface or when a handoff needs them: names, parameters, and return values.
- Keep tightly coupled work local. For authorized delegation, bound each scope and require evidence.
- Map each requirement to a deliverable and an observable acceptance signal. When scope changes, retire superseded checks explicitly and identify which earlier results still apply.

## Actionable Tasks

Break work into behaviors that can each be verified through the relevant layers. Name only prerequisites that actually block a task. When one task stalls, continue independent work. Detail the next steps as decisions settle.

For broad migrations that cannot land one behavior at a time, introduce compatibility first, migrate callers in verifiable batches, then retire the old path once no caller needs it. If only the integrated result can be tested, make that final check explicit.

For a requested implementation plan, provide a Chinese task list. State the objective, affected scope, acceptance check, and material constraints. Refer to finding numbers when they already explain the rationale.

- **Objective and rationale:** The change and its demonstrated benefit or risk.
- **Scope and approach:** Affected files, modules, APIs, or data, and minimal implementation steps.
- **Testing and acceptance:** Appropriate checks and observable completion criteria.
- **Constraints:** Areas to leave untouched and compatibility to preserve.

Add these details when they help execute or verify the task:

- **Interface:** The names, parameters, and return values this task consumes and produces.
- **Validation signal:** The concrete command, the observable result expected before the change, and the observable result expected after it.

In an `impy` workflow, put direct prerequisite IDs in `depends_on`. Use `impy ready ID` to choose unblocked work and keep `next_action` current. When a prerequisite reopens, reset affected running or completed tasks in the same patch and recheck their results. If the user requests a plan document, deliver it in the requested location.
