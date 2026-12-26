# Review

Operational detail for reviews. Scope and verification follow `SKILL.md`.

- Confirm the review target and baseline: PR, base/head commits, staged or unstaged changes, or repository-wide scope. State the baseline as unknown when it cannot be established.
- Keep review-only work read-only; isolate any experiment that needs edits.
- Use the five layers in [analysis.md](analysis.md) for design or structure reviews. A single-defect review does not need them.
- For review-only requests, closure means completing the evidence-backed review; recommended fixes do not require implementation unless authorized.

## 需求与工程质量

从用户要求、验收条件或关联规格逐项追到实际行为，找遗漏、部分实现和语义偏差。再从改动反查是否引入了范围外的行为。缺少依据时标明哪些要求无法核实。

另按项目约定和下列风险检查工程质量。核对测试是否经过真实故障路径，模拟结果是否符合依赖契约。两方面的发现合并去重，按严重性排序。

## 风险与分级

- 区分本次引入、因此暴露和原本存在的问题。同一根因合并为一条。
- 报告前复核每条候选发现：触发路径是否可达，调用方是否已经保证输入合法，是否存在反证，是否属于本次引入。站不住的降为证据缺口。
- 架构审查检查边界和依赖方向、数据模型及所有权、复杂度是否超过问题本身、并发和状态、失败模式、信任边界上的安全、资源生命周期、兼容性、可测试性。
- 代码审查检查正确性、边界条件、错误处理、状态变化、资源生命周期、可维护性，以及测试是否锁住相关行为；按风险检查安全、性能和并发。
- 审查新增代码是否必要。建议删除或复用时，指出具体位置，说明怎样保留契约，核对复杂度是否转移给调用方。纯简化建议列为可选，不凭行数、实现数量或个人偏好报缺陷。
- 严重程度依据可达性、影响范围、后果和恢复成本判断。缺少生产环境证据时，不推断生产事故规模。
  - 阻断：有证据表明可达路径违反关键验收要求，造成实质性错误、数据损失、安全风险或不可接受的兼容性破坏。
  - 应修：已证实的局部缺陷，或重要行为存在验证缺口。
  - 可选：具有明确收益的结构、清晰度和维护性改善。
- 验证缺口：规格暗示或调用路径可达的输入没有检查覆盖时，写明该输入和合理调用方期望的行为。阻断项仍需要可达的触发和证据。

## Output

Order findings by severity. Omit the Verification Gaps section when no such input exists.

Use Chinese. Start with the judgment and findings. Add a separate structure assessment only when a design tradeoff warrants it. The following structure is available for longer reviews.

```text
[Core Judgment]
Code changes: Ready to merge / Needs fixes / Insufficient evidence: [reason]
Design proposals: Worth doing / Not worth doing: [reason]

[Structure Assessment]
Sound / Acceptable / Needs rework: [technical basis]

[Key Issues]
- [Severity] [location, trigger, impact, evidence, minimal fix]

[Key Insights]
- [Data relationships, avoidable complexity, or compatibility risks not already covered]

[Verification Gaps]
- [Missing tests or unresolved evidence]
```

Choose the judgment appropriate to the request; for repository-wide reviews, summarize risk rather than inventing a merge verdict. If no issues are found, say so directly and state material coverage limits.

When the user requests an implementation plan, use [plan.md](plan.md).
