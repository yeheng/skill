# 来源与取舍

2026-12-21 起，技能更名为 `dao`，乐子改名无为（Wuwei），波子改名有为（Youwei）。下文保留历史名称。检查点工具和环境变量沿用 `bin/impy` 和 `IMPY_STATE_DIR`。新建记录使用 `dao` 标签，原记录保留 `impy` 标签。

本文件合并了乐子与波子两份来源记录，用于修改本技能时核对来源、许可证和设计取舍。普通开发、调试、重构和审查不读本文件。正文里的规则以 `SKILL.md` 为准。这里不重复那些规则，也不收录上游技能正文。事实与判断分开写。

## 工作流与验证（2026-12-26）

同一版本的 [grill-me](https://github.com/mattpocock/skills/blob/688f28b1fffc493a91d0d92f4a41ec1a8a853194/skills/productivity/grill-me/SKILL.md) 与 [grilling](https://github.com/mattpocock/skills/blob/688f28b1fffc493a91d0d92f4a41ec1a8a853194/skills/productivity/grilling/SKILL.md) 提供按决策依赖分轮提问的思路。两角色共享追问指南，保留用户结束讨论和授权执行的选择。

对照 [mattpocock/skills](https://github.com/mattpocock/skills/tree/688f28b1fffc493a91d0d92f4a41ec1a8a853194/skills)（MIT）的 writing-for-agents、to-tickets、wayfinder、diagnosing-bugs、tdd、code-review、handoff 和 retro。借鉴按场景加载、按行为拆解、依赖与未知分开处理、原场景复验、模拟契约核对和按失败原因改进评测。工作流由模型按需选择，沿用双角色证据要求和现有存储格式。

## 乐子的来源

The five analysis layers in [analysis.md](analysis.md) and the `[Core Judgment]` / `[Taste Rating]` sections in [review.md](review.md) come from the publicly circulated Linus Torvalds review prompts, for example <https://gist.github.com/srijanshukla18/3fffcc32189bed21fa4883b407d80d26> and its Chinese variants, which use the same layers and a 品味评分 of 好品味 / 凑合 / 垃圾.

Impy keeps that structure and changes two things: it does not impersonate a person, and every finding needs a reachable trigger, evidence, and a severity the evidence supports. Do not add role-play instructions, insult ratings, or claims that a prompt alone proves a defect.

## 波子的调研引用与取舍

检索日 2026-12-07。本文件用于修改波子时核对来源、许可证和设计取舍。普通开发、调试、重构和审查不读本文件。2026-12-08 的补充调研见末节。

## 检索边界

合格来源必须能打开规范、仓库文件或本地全文。博客和目录页只用来发现线索。镜像和浅层 fork 并入上游。

第二轮补到 Sentry 与 Khasky 后，没有出现新的生命周期阶段，检索停止。未覆盖私有技能、排行榜上的全部仓库，以及移动端、内核和数据工程等专用技能。Cursor、Codex 与 VS Code 文档当时只核对了检索摘录。因此“相关技能”不是绝对穷尽。

## 来源

| 来源 | 位置 | 提交或版本 | 日期 | 许可证 | 本次核对 |
| --- | --- | --- | --- | --- | --- |
| Agent Skills 规范 | https://agentskills.io/specification.md ；https://github.com/agentskills/agentskills | `83021e2be457` | 提交 2026-11-04 | 仓库 SPDX 为 Apache-2.0；README 写明代码 Apache-2.0、文档 CC-BY-4.0 | 规范页全文 |
| Grok Skills | 本机用户指南 `08-skills.md` | 无版本号 | 阅读 2026-12-07 | 未标 | 格式与 frontmatter |
| OpenAI | https://developers.openai.com/codex/skills ；https://developers.openai.com/api/docs/guides/tools-skills ；https://github.com/openai/codex/blob/1a9a11d16852eb4f7b6782e3d0af9f0f91987220/docs/skills.md | 旧实验文档 `1a9a11d` | 摘录 2026-12-07 | 未单列 | 检索摘录。旧文档把 description 限制为 500 字符；现行 API 文档改称遵循规范 |
| Cursor | https://cursor.com/docs/skills | 未标 | 摘录 2026-12-07 | 未标 | 检索摘录 |
| VS Code / Copilot | https://code.visualstudio.com/docs/agents/reference/agent-skills-reference | 页面标 2026-11-30 | 摘录 2026-12-07 | 未标 | 检索摘录 |
| anthropics/skills | https://github.com/anthropics/skills/tree/c82f95bc9d46/skills/skill-creator | `c82f95bc9d46` | 2026-12-04 | `skill-creator` 为 Apache-2.0；仓库级 SPDX 为空 | README、许可证和写作结构 |
| obra/superpowers | https://github.com/obra/superpowers/tree/22f0b463e7a5/skills | `22f0b463e7a5`，说明为 v7.0.2 | 提交 2026-11-03 | MIT | 调试、验证、计划、TDD、请求审查 |
| addyosmani/agent-skills | https://github.com/addyosmani/agent-skills/tree/57d90c8b288b | `57d90c8b288b`，插件 0.6.19 | 2026-12-03 | MIT | 审查、增量、调试、简化、计划 |
| mattpocock/skills | https://github.com/mattpocock/skills/tree/b2fb44151ea2/skills/engineering | `b2fb44151ea2` | 2026-12-07 | MIT | 审查与模块设计全文；其余看了结构 |
| getsentry/skills | https://github.com/getsentry/skills/tree/a582c51ee29d | `a582c51ee29d` | 2026-11-14 | Apache-2.0 | 三个技能的开头 |
| khasky/awesome-agent-skills | https://github.com/khasky/awesome-agent-skills/tree/b731bd3ef968 | `b731bd3ef968` | 2026-12-07 | MIT | 缺陷修复、架构审计、代码审查的开头 |
| Google eng-practices | https://google.github.io/eng-practices/ ；https://github.com/google/eng-practices/blob/3bb3ec25b3b0/review/developer/small-cls.md | `3bb3ec25b3b0`；仓库已归档 | 提交 2024-09-19 | 站点写 CC-BY 3.0；GitHub SPDX 为 `NOASSERTION` | 许可页、小变更前 80 行、审查关注点摘录 |
| Impy | 本机 `impy/` | 无版本文件 | 阅读 2026-12-07 | 未找到 LICENSE | `SKILL.md` 与四份 references |
| 数据结构原则 | https://lwn.net/Articles/193245/ | 邮件 2006-06-27 | 页面核对 2026-12-07 | 邮件存档 | 核对了“围绕数据结构及其关系设计”这一句 |
| 特殊情况原则 | https://github.com/mkirchner/linked-list-good-taste | 未再取提交 | 检索 2026-12-07 | 未重取 | 2016 TED 访谈的二手转述，未打开官方转录 |

排除且未当作合格正文：未合并的 brooks-lint PR，superpowers 的浅层 fork，只见到摘录的语言大全型审查技能，以及营销聚合页。

## 取舍

以下是根据上表作出的判断，不是上游原文。

采用的思想：证据先于修改；新鲜命令先于完成声明；一次自洽且最小的完整变更；审查只读、允许零发现；项目约定优先；用数据结构表达不变量，把偶然特殊情况并入正常情况。

调整后留下的：有测试就补最窄测试，不强制先写失败测试。规格和实现都要看，但不拆子代理。100 行、1000 行只作为 Google 文档中的经验事实，不写进正文。

拒绝加回正文的设计：

- 多代理、技能互相调用、脚本、状态库、HTML 报告和评测循环。
- 强制红绿、四阶段仪式、固定行数、气味百科和危险形状手册。
- React、Django、包管理器、测试命令或目录结构。
- 默认撰写 ADR 或架构图，以及五轨道架构审计。
- 品味评级用词和攻击性表达。
- 直接复用 MIT、Apache 或 CC 正文。改技能时重写规则，不粘贴上游段落。

许可证约束：MIT 与 Apache-2.0 允许在遵守许可证时复制，本技能仍然只吸收思想。Google 材料按站点所述为 CC-BY 3.0，转述想法时保留本文件里的出处即可。Impy 没有许可证，只作本地对照。

## 开放式问题与 Linus 式审查

以下正文在后续评估中读过，判断写在这里，规则仍以 `SKILL.md` 为准。

| 来源 | 提交 | 日期 | 许可证 | 核对 |
| --- | --- | --- | --- | --- |
| https://github.com/UditAkhourii/adhd/blob/2323530f91cf/skills/adhd/SKILL.md | `2323530f91cf` | 2026-12-05 | MIT | 全文 |
| https://github.com/ayghri/i-have-adhd/blob/cac5dd3efd9e/skills/i-have-adhd/SKILL.md | `cac5dd3efd9e` | 2026-12-06 | MIT | 全文 |
| https://github.com/webbrain-one/adhd-and-47-tabs/blob/277de5964229/adhd-and-47-tabs/SKILL.md | `277de5964229` | 提交 2026-08-05 | MIT | 结构与元数据；元数据写明改编自上一份 |

当时将开放式问题收成一个符合结构标准的推荐。此规则由末节的取舍更新。Linus 式审查是结构标准的只读用法，仍遵循原有表达和证据要求。继续拒绝并行认知框架、按新颖度打分、多代理发散，以及会话级输出模式、交给读者执行的步骤、时间估计和列表条数上限。

后续用户明确要求为 `code-craft` 增加独立人格“波子”，并以称呼触发，取代先前对人格的取舍。最初的人格限于称呼和表达风格，后续扩展见下节。

## 创造性研究与创作

2026-12-08 补查以下来源。只吸收与波子决策有关的方法，按本技能语境重写规则。

| 来源 | 核对内容 | 采用的做法 |
| --- | --- | --- |
| [MITRE TRIZ Prism](https://itk.mitre.org/toolkit-tools/triz-prism/) | 官方工具流程 | 从具体难题抽出普遍结构，找其他领域的解法并带回原约束 |
| [Analogical Transfer](https://github.com/kimasplund/thinkbetter-skills/blob/main/skills/analogical-transfer/SKILL.md) | 技能正文，2.2.1，注明 MIT | 比较可对应的关系、迁移成立的条件和类比失效之处 |
| [Superpowers Systematic Debugging](https://github.com/obra/superpowers/blob/main/skills/systematic-debugging/SKILL.md) | 技能正文的对照与假设检验 | 通过基线、可区分的预测和最小实验获取因果证据 |
| [Hermes Creative Ideation](https://github.com/NousResearch/hermes-agent/blob/main/optional-skills/creative/creative-ideation/SKILL.md) | 技能正文，2.1.0，注明 MIT | 创意指出具体机制和实际情境，方法随题材与卡点选择 |
| [BMad Design Thinking](https://cis-docs.bmad-method.org/how-to/design-thinking/) | 官方设计思考指南 | 用场景、分镜或原型检查设想在人们实际使用时会发生什么 |

本次将达·芬奇、高斯、特斯拉和莎士比亚作为用户提供的能力参照，分别落实为观察与联结、抽象与发现、构造与实验、想象与创作。它们服务于同一次解题，具体组合由问题决定。

开放式问题按用户意图区分探索和决策。探索交付实质不同的方向和已有发现，决策收成有证据的推荐。人格也指导点名后的非技术创作。工程中的探索可以接到已授权的实现，日常修复、只读审查、接口兼容和验证继续按正文的任务规则处理。

## 合并后的取舍变更

2026-12-14，两个技能合并为一个技能的两个角色，目录沿用 `impy`。以下变更取代上文中与之冲突的取舍：

- 状态库和 `bin/impy` 不再是乐子独有。波子角色也可以按共享核心的规则使用检查点。波子原先“拒绝脚本和状态库”的决定只保留为历史记录。
- 四份阶段指南对乐子是强制的（简单任务除外），对波子按需。波子原先“拒绝强制阶段仪式”的决定仍然有效。
- 简单任务不读指南、不建检查点，两个角色相同。
- 触发描述合并为一份：点名走对应角色，未点名的 Linus 式请求走乐子，其余工程任务走波子。
- 两个角色共用一套结构标准、审查、严重程度和验证规则。缺陷修复的证据要求按角色区分，写在各自的角色文件里。
- 上文其余被拒绝的设计（多代理发散与并行认知框架、强制红绿、固定行数、攻击性评级、框架和工具清单等）保持拒绝。授权下把独立工作交给子代理并由主代理复核，按 `SKILL.md` 执行，不属于被拒绝的多代理发散；上文「调整后留下的」里的“不拆子代理”是合并前的历史记录。
- 四份阶段指南在合并时逐字保留。`implement.md` 的稳定复现、`review.md` 的验证缺口和品味评级没有改动。
- 2026-12-14 起上一条（“四份阶段指南在合并时逐字保留”）作废：见下节「规则归并」。

## 规则归并

2026-12-14，同一天内两次修改本技能：

- 正文新增优先级规则：角色文件和阶段指南只补充操作细节，与 `SKILL.md` 冲突时以 `SKILL.md` 为准。
- 四份阶段指南删去与 `SKILL.md` 重复的规则（计划、证据、验证、审查复核与严重程度），只保留基线快照、子代理范围、外部检索标准、输出模板、packet 审查和收尾核对。
- `roles/impy.md` 的五层不再重复 `analysis.md`，改为指向它。
- `review.md` 删除 "personal preferences" 分类（与正文的“个人偏好不列为问题”冲突），严重程度改用正文术语。
- `review.md` 的 `[Taste Rating] Good taste / Acceptable / Garbage` 改为 `[Structure Assessment] Sound / Acceptable / Needs rework`。此前“品味评级用词”列为拒绝加回的设计，合并时留在指南里属于遗漏；现按中性词处理，评级只针对设计。
- 波子按需读指南，规则已全部在 `SKILL.md` 中，不受本次精简影响。
- 2026-12-14 去重：frontmatter 描述压到 6 行；两个角色文件不再复制 `SKILL.md` 的人格段，`impy.md` 不再复制加载表和检查点段，`bozi.md` 不再复述指南与检查点规则。缺陷修复的证据仍按角色区分，留在各自文件里。
- 2026-12-14 评测发现的回归与修正：描述压缩时把“点名波子做非技术创意或写作时也适用”改成无条件能力，`discovery.json` 的 `nontechnical`（“今天看了个乐子，帮我写首诗”）因此误激活；pre 臂不激活。两轮改写（“波子也做非技术创意与写作”“点名‘波子’‘Bozi’（含非技术创意与写作）时用波子”）都没过，`nontechnical` 仍激活 bozi；括号写法读作能力而非条件。改回原条件句式“点名波子做非技术创意或写作时也适用”，代价是比首版多 5 tokens（191 对 186）。

## E 方案（2026-12-14）

- 明确点名优先于方法，双角色仅按用户明确分工启用。保留非技术创作的条件句。原先四条未点名但期待乐子的执行用例改为显式调用，默认路由另测。
- 工程底线常驻，详细分级和修改规则移至对应指南。波子的探索和创作分开加载。阶段指南不能改变角色对缺陷复现的要求。
- 检查点沿用现有格式。完成记录含跳过项时告警，必需验收受阻保留 blocked。恢复先核对最新目标与证据时效。新增案例为开发样本，结构测试不证明宿主行为。

## 文档核对（2026-12-14）

按当前文件核对上文记录，以下表述与事实不符。规则仍以 `SKILL.md` 为准；本次只改记录，不改正文与指南。

- 「规则归并」写四份阶段指南删去了与 `SKILL.md` 重复的严重程度规则。核对结果：`SKILL.md` 没有严重程度术语，只写“按严重性排序，需分级或分析验证缺口时读审查指南”；`review.md` 仍是阻断 / 应修 / 可选与验证缺口的唯一定义处。删去的是与正文重复的表述，严重程度本身没有从指南移走，与「E 方案」的“详细分级和修改规则移至对应指南”一致。
- 同条写指南“只保留基线快照、子代理范围、外部检索标准、输出模板、packet 审查和收尾核对”。核对结果：`review.md` 还保留风险与分级，以及架构审查和代码审查两份检查清单，不在该清单内。
- 同节写 `review.md` 删除 "personal preferences" 分类并“严重程度改用正文术语”。核对结果：`review.md` 仍有“个人偏好不列为问题”一行，与正文一致；严重程度术语没有改用正文术语，见上一条。被删除的具体内容无法从当前文件核对。
- 「合并后的取舍变更」写 `implement.md` 的稳定复现没有改动。核对结果：复现要求已按角色拆到 `roles/impy.md` 与 `roles/bozi.md`，`implement.md` 改为按当前角色的证据阈值。

## 表达与工程取舍（2026-12-20）

以下三份技能均标注 MIT。只吸收方法，按本技能语境重写，不依赖外部技能或会话模式。

| 来源 | 核对版本 | 取舍 |
| --- | --- | --- |
| [blader/humanizer](https://github.com/blader/humanizer/blob/main/SKILL.md) | 5.0.2，文件对象 `64965f62df71` | 以读者和作者语气为准，减少套话，保护引文和判断强度。省去英文词表，不在润色时自行补事实。 |
| [ayghri/i-have-adhd](https://github.com/ayghri/i-have-adhd/blob/main/skills/i-have-adhd/SKILL.md) | 文件对象 `6c42757ffae3` | 恢复任务时交代进度，长清单分组。仅在确需用户操作时给出有序步骤。沿用先前对每轮复述、固定条数和例行估时的取舍。 |
| [DietrichGebert/ponytail](https://github.com/DietrichGebert/ponytail) | 本机插件 5.4.0 的主技能与审查指南 | 将消除工作扩展到日常实现，要求简化建议能保留契约，说明适用条件。保留原有复用顺序和角色证据要求，省去模式分级、固定注释和结尾。 |

2026-12-21 起，乐子和波子可按需使用独立的 `humanizer`（核对版本 5.0.2）。上游面向英文，允许在原稿和所给材料之外补充确信属实的细节。这里保留更严格的事实边界，基础表达和创作仍可独立完成。
