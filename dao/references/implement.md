# Implementation

Operational detail for authorized modifications. Scope, structure standards, evidence, and verification rules live in `SKILL.md`.

- Establish the baseline as in [plan.md](plan.md). Record failures or blocked checks without resetting user edits. Update the plan and baseline coverage when scope changes.
- Establish the callers, tests, configuration, and interfaces that must change to complete the goal before minimizing the diff.
- Beyond three nesting levels, check for early returns or a better model. Do not remove necessary business logic merely to reduce branches.
- For high-risk changes to a public contract, shared data, concurrency, or compatibility, review a packet containing the diff, acceptance criteria, and baseline. Use a subagent only under the rule in [plan.md](plan.md); give it the packet and necessary raw inputs. Otherwise check the packet in the current session and report that limitation. An objection needs a reachable trigger and evidence before it changes the deliverable.
- Compare post-change checks against the baseline and inspect the final diff. For documentation or skill edits, check structure, references, and instruction consistency; structural success does not prove behavioral reliability.

## 故障定位与复验

- 按当前角色的证据要求，先确定能识别用户所述症状的检查。保留原始场景，逐项缩减输入、配置或调用链，每次确认仍是同一故障。用实验区分假设时，先说明预期变化，尽量一次只改一个变量。
- 偶发故障先提高复现率，再在相同条件下比较修复前后的失败次数和总次数。性能问题先测基线，再用相同负载和指标复测。
- 修复后复验最小复现和原始场景。按角色规则采用替代证据时，重新核对因果链。再跑相关检查，保留回归覆盖，说明仍未验证的部分。

# Verification and Closure

- Check boundary mocks against a real response, documented contract or contract test, including relevant errors and side effects. Exercise the changed behavior through the real call path when a mock would bypass it.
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
