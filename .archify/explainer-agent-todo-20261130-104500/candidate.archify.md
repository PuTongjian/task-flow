# Agent Todo 架构方案 {#agent-todo}

首版采用本地 Web 应用、SQLite 和后台 Worker。产品管理任务和执行记录，Codex 与 Claude Code 负责实际开发。

- 项目包含多个清单。任务用父任务 ID 表示嵌套层级。
- 用户可手动建任务，也可用对话和自定义 Skill 生成可编辑草稿。
- 一条任务可以执行多次。每次执行都保留输入、日志和代码变更。

@answer scope="首版假设为单用户、本地运行、Git 项目"
@meta locale=zh-CN
@source codex title="Codex 非交互模式" url=https://learn.chatgpt.com/docs/non-interactive-mode
@source claude title="Claude Code 非交互模式" url=https://code.claude.com/docs/en/headless
@source skills title="Agent Skills 规范" url=https://agentskills.io/specification
@source sqlite title="SQLite 递归查询" url=https://sqlite.org/lang_with.html
@source worktree title="Git worktree" url=https://git-scm.com/docs/git-worktree
@source appserver title="Codex App Server" url=https://learn.chatgpt.com/docs/app-server

## 一条任务如何走到验收 {#flow}

@workflow id=task-flow title="从任务草稿到代码验收"
| role frontend | 用户操作 |
| role backend | 本地应用 |
| role external | 编程 Agent |
| author | 手动建任务 | frontend |
| plan | 对话与 Skill | frontend |
| todo | 校验并保存 | backend |
| queue | 创建运行记录 | backend |
| agent | 执行开发任务 | external |
| review | 验收变更 | frontend |
| author > todo | |
| plan > todo | 确认草稿 |
| todo > queue | 点击执行 |
| queue > agent | |
| agent > review | 返回结果 |

规划模块使用结构化输出。模型可返回带临时 ID 和父 ID 的任务草稿，应用校验后供用户编辑。确认时用一笔事务保存整棵子树。首版可用只读 Codex 会话完成规划。[](source:codex)

技术栈建议用 React + Vite、Node.js + TypeScript、SQLite。后台 Worker 从 SQLite 领取任务，前端用 SSE 查看运行事件。

## Todo 和运行记录怎么存 {#data}

| 实体 | 首版字段与规则 |
| --- | --- |
| `Project` | 名称、仓库路径、默认 Agent、验证命令。 |
| `TodoList` | 项目 ID、名称、顺序。 |
| `Todo` | 清单 ID、父任务 ID、标题、Markdown 描述、验收标准、顺序、状态。 |
| `Run` | 任务 ID、任务和 Skill 快照、Agent、会话 ID、Git 基线、工作目录和结果。 |

SQLite 保存任务结构和状态。任务表按清单和父任务 ID 查询。移动节点时校验同一清单，并防止父子循环。父任务进度由子任务汇总，首版把执行入口放在叶子任务上。[](source:sqlite)

任务状态可用待办、进行中、待验收、完成。运行独立记录排队、运行、成功、失败、取消和中断。失败后再次执行会创建一条新记录。

## Skill 如何维护 {#skills}

采用 `SKILL.md` 目录格式。公共 Skill 放在应用的本地目录，项目 Skill 可随仓库进 Git。用户可以在应用中创建、编辑或导入 Skill。SQLite 保存索引、作用范围和版本。[](source:skills)

规划 Skill 定义如何提问和拆任务。执行 Skill 定义实现或验证步骤。用户在对应阶段选择 Skill，运行前把正文和用到的附件固化为快照。首版可把说明和引用文件交给 Agent，并由适配器处理路径。

## 本地 Agent 如何接入 {#runner}

| 接入 | 使用场景 |
| --- | --- |
| `codex exec --json` | 首版接入 Codex，读取结构化运行事件。 [Codex 文档](source:codex) |
| `claude -p --output-format stream-json` | 接入 Claude Code，沿用同一个任务入口和运行页。 [Claude Code 文档](source:claude) |
| Codex App Server | 产品需要在运行中展示原生权限确认、继续会话或发送补充指令时评估。 [App Server 文档](source:appserver) |

Worker 从选定的 Git 提交创建独立 worktree。首版每个仓库同一时刻运行一个任务。成功后展示 diff 和验证结果，由用户验收并决定是否合入。后续任务从包含所需变更的提交开始。[](source:worktree)

SQLite 用事务领取任务。运行事件和 Git diff 存在本地，页面重连可补读。重启后先核对在途 Run 和工作目录。无法确认结果时标记中断，保留现场供用户查看和重试。

## 第一版的验证顺序 {#mvp}

- [ ] 建立两个清单，创建三级任务并移动节点，保存后重启应用确认结构仍然正确。
- [ ] 给一条叶子任务运行 Codex，查看事件、diff 和验证结果，再完成验收。
- [ ] 用自定义规划 Skill 生成任务草稿，编辑后一次保存整棵子树。
- [ ] 用同一条任务走 Claude Code，验证执行、取消和失败记录能在同一运行页查看。
