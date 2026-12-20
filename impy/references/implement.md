# Implementation

Operational detail for authorized modifications. Scope, structure standards, evidence, and verification rules live in `SKILL.md`.

- Establish the baseline as in [plan.md](plan.md). Record failures or blocked checks without resetting user edits. Update the plan and baseline coverage when scope changes.
- Establish the callers, tests, configuration, and interfaces that must change to complete the goal before minimizing the diff.
- Beyond three nesting levels, check for early returns or a better model. Do not remove necessary business logic merely to reduce branches.
- For high-risk changes to a public contract, shared data, concurrency, or compatibility, review a packet containing the diff, acceptance criteria, and baseline. Use a subagent only under the rule in [plan.md](plan.md); give it the packet and necessary raw inputs. Otherwise check the packet in the current session and report that limitation. An objection needs a reachable trigger and evidence before it changes the deliverable.
- Compare post-change checks against the baseline and inspect the final diff. For documentation or skill edits, check structure, references, and instruction consistency; structural success does not prove behavioral reliability.

# Verification and Closure

- Bug fixes follow the active role’s evidence threshold. Recheck the original failure or the causal evidence accepted by that role, then affected checks. Retain regression coverage and explain residual uncertainty.
- Test observable behavior through the interface and call path that expose it. Derive expected results independently from requirements, known-good examples, or worked calculations rather than duplicating the implementation. Validation changes cover valid, invalid, and boundary inputs plus critical failure paths; refactoring compares behavior before and after the change.
- Check each acceptance criterion against the deliverable and its verification evidence. Externally blocked work stays incomplete: record its blocker and resumption requirements.
- Review the final diff for reachable regressions, compatibility and unintended scope. Fix introduced blockers and confirmed defects within authorization, rerun affected checks and report optional improvements separately.

## 修改范围

- 一次修改只完成一件自洽的事，并带上理解它所需的调用或测试。
- 优先复用项目里的现有能力，其次语言或平台自带能力，再其次已安装的依赖；都不合适才写新代码。新的依赖、框架或工作流需要当前问题证明其必要性。
- 简化方案依赖特定条件时，说明条件和需要重新评估的具体变化。
- 差异包含完成目标、修复已证实缺陷和必要验证所需的全部改动。不混入无关的格式化、重命名、目录调整、重构、依赖升级或生成文件变化。删除本次造成的无用代码，无关的既有死代码保持不动。
- 以保持行为为目标的重构不改变可观察行为，也不夹带功能。移动或合并代码时保留必要的校验和错误处理。
- 仅当需求证明原断言错误时才调整测试。
