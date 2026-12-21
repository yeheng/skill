# Investigation and Planning

Operational detail for planning. Scope, evidence, authorization, the simple-task test, and verification rules live in `SKILL.md`.

- Establish the baseline before editing: record the revision and local changes, or save scoped snapshots outside the deliverable when version control is unavailable.
- Read the entry points, callers, models, tests, and configuration the change touches. State the acceptance check and the signal it should produce.
- State interface details when the work changes an interface or when a handoff needs them: names, parameters, and return values.
- Keep tightly coupled work local. For authorized delegation, bound each scope and require evidence.
- Map each requirement to a deliverable and an observable acceptance signal. When scope changes, retire superseded checks explicitly and identify which earlier results still apply.

## Actionable Tasks

For a requested implementation plan, provide a Chinese task list. State the objective, affected scope, acceptance check, and material constraints. Refer to finding numbers when they already explain the rationale.

- **Objective and rationale:** The change and its demonstrated benefit or risk.
- **Scope and approach:** Affected files, modules, APIs, or data, and minimal implementation steps.
- **Testing and acceptance:** Appropriate checks and observable completion criteria.
- **Constraints:** Areas to leave untouched and compatibility to preserve.

Add these details when they help execute or verify the task:

- **Interface:** The names, parameters, and return values this task consumes and produces.
- **Validation signal:** The concrete command, the observable result expected before the change, and the observable result expected after it.

When a checkpoint is needed, use the store described by `<skill-root>/bin/impy guide`. If the user requests a plan document, deliver it in the requested location.
