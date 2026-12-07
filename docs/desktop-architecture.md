# Task Flow 架构

Task Flow 以项目为单位组织需求与任务。用户可在桌面端或 Codex 中维护项目资料、选择规则拆分需求、运行任务并回查结果。每次运行经过可复现的验证，再由用户在桌面端审核具体的交付版本。

## 技术栈

| 层 | 技术 | 职责 |
| --- | --- | --- |
| 桌面 | Tauri 2 + React + TypeScript + Vite + shadcn/ui + Tailwind CSS v4 | 项目工作区、任务树、规则编辑、执行记录、审核收件箱 |
| 应用核心 | Rust + Tokio + Serde | 项目、拆分规则、任务树、运行状态、验证与审核的业务规则 |
| 持久化 | SQLite + SQLx，结构化 Markdown | SQLite 保存应用写入和运行状态。项目目录保存可阅读、可提交、可导入的 Markdown |
| Agent | Codex App Server、本地 Git 和工作区快照 | 会话、选用 Skill、执行事件、运行快照和代码差异 |
| 外部入口 | Rust CLI 用 clap，MCP 用官方 Rust SDK `rmcp` 的 stdio transport | 同一可执行文件提供命令和 MCP 服务，Codex Plugin 负责安装入口与流程 Skill |
| 文档 | YAML frontmatter + CommonMark，Rust 文档 lint | 解析类型化字段和 Markdown 节点，检查跨文件引用与业务约束 |
| Monorepo | pnpm workspace + Cargo workspace | pnpm 管桌面前端和仓库脚本，Cargo 管桌面 Rust、共享核心和 CLI |

[Tauri IPC](https://v2.tauri.app/develop/calling-frontend/) · [Codex App Server](https://learn.chatgpt.com/docs/app-server) · [MCP Rust SDK](https://github.com/modelcontextprotocol/rust-sdk) · [Cargo Workspaces](https://doc.rust-lang.org/cargo/reference/workspaces.html) · [pnpm Workspace](https://pnpm.io/workspaces)

### 本地后端各项技术的职责

| 技术 | 类型 | 在 Task Flow 中做什么 |
| --- | --- | --- |
| Rust | 编程语言 | 编写共享业务核心、桌面命令和 CLI/MCP 入口。 |
| Tokio | Rust 异步运行时 | 调度后台任务和 I/O，例如等待 Codex 子进程、读运行日志和处理取消。 |
| SQLite | 嵌入式数据库 | 将任务、运行队列、审核和事务写入本机数据库。 |
| SQLx | Rust SQL 工具库 | 从 Rust 执行 SQL、管理事务和运行 SQLite 数据库迁移。 |

例如用户点「执行」时，Tauri IPC 把请求送进 Rust。Rust 校验任务后用 SQLx 将 Run 写入 SQLite。Tokio 调度的后台 Worker 领取 Run，启动 Codex 并持续读取事件。这里由 Tauri 提供桌面框架和 IPC，自定义业务规则由 Rust 核心负责。CLI/MCP 也可调用这个核心。 [Rust](https://rust-lang.org/learn/) · [Tokio](https://tokio.rs/tokio/tutorial) · [SQLite](https://sqlite.org/about.html) · [SQLx](https://docs.rs/sqlx/latest/sqlx/) · [Tauri IPC](https://v2.tauri.app/concept/inter-process-communication/)

## 目录结构

```text
task-flow/
├── Cargo.toml                      # Rust workspace
├── package.json
├── pnpm-workspace.yaml             # apps/desktop 和 scripts
├── .agents/skills/verify-task-flow/ # 开发本项目时的可复现验证
├── apps/
│   └── desktop/
│       ├── package.json
│       ├── vite.config.ts
│       ├── components.json
│       ├── src/
│       │   ├── app/
│       │   ├── components/ui/
│       │   ├── index.css
│       │   ├── ipc/
│       │   └── features/
│       │       ├── projects/       # 项目信息、资料和功能地图
│       │       ├── planning/       # 拆分规则、版本和任务草稿
│       │       ├── tasks/          # 清单、任务树、验收标准
│       │       ├── runs/           # 时间线、检查、证据、diff
│       │       ├── reviews/        # 人工审核收件箱与审核详情
│       │       └── extensions/     # 用户 Skill 和 Codex Plugin
│       └── src-tauri/
│           ├── Cargo.toml
│           ├── tauri.conf.json
│           ├── capabilities/
│           └── src/                # IPC、托盘和 Worker 生命周期
├── crates/
│   ├── task-flow-core/
│   │   ├── Cargo.toml
│   │   ├── migrations/
│   │   └── src/
│   │       ├── projects/
│   │       ├── planning/
│   │       ├── tasks/
│   │       ├── runs/
│   │       ├── verification/
│   │       ├── reviews/
│   │       ├── documents/          # AST、格式版本、导入导出和 lint
│   │       ├── storage/            # SQLite、事务和文档导出队列
│   │       ├── agents/codex/
│   │       └── git/
│   └── task-flow-cli/
│       ├── Cargo.toml
│       └── src/                    # CLI 命令和 MCP 工具映射
├── plugins/
│   └── task-flow-codex/
│       ├── .codex-plugin/plugin.json
│       ├── .mcp.json
│       └── skills/task-flow/SKILL.md
├── scripts/                        # pnpm 包，仓库检查与打包脚本
└── docs/
```

桌面和 CLI 都依赖 `task-flow-core`。共享核心统一校验任务树、执行状态、审核条件及文档格式。Tauri 管理窗口、托盘和后台 Worker 的生命周期，并通过 `tauri::async_runtime` 在现有 Tokio 运行时中启动 Worker。独立 CLI/MCP 进程按需启动自己的 Tokio 运行时。CLI 将参数转换为应用命令，MCP 将已声明的工具转换为同一组命令。桌面组件、主题和 Vite 配置随桌面包维护。Codex Plugin 随独立入口发布，工程脚本由仓库和 CI 调用。 [Tauri 异步运行时](https://docs.rs/tauri/latest/tauri/async_runtime/)

## 项目、规则和任务

- **项目**有稳定 ID、用户选择的本地目录、简介和资料清单。可登记已有需求 Markdown 的路径与章节。登记时保留文件原有结构。拆分时记录 Git 版本或内容摘要，需求变化后可定位受影响的任务。
- **任务**属于一个清单，使用 `parent_id` 组成可嵌套任务树。每条任务有来源、目标、子任务和验收标准。任务详情可手动编辑，父任务展示子任务进度，首版从叶子任务发起运行。
- **拆分规则**是项目可编辑、可复制、可设默认值的版本化文档。规则有两部分。正文指导模型按什么粒度、什么思路拆分。结构化字段约束哪些任务需要来源、依赖或验证方式。规则可引用一个规划 Skill，具体版本在规划开始时固定。
- **从需求生成**时先读取资料快照、现有任务和规则，再生成带标题、来源、父子关系和验收项的草稿。应用显示新增、修改和重叠项。确认时检查需求、规则和原任务版本，整批写入。重复拆分沿用草稿明确引用的现有任务 ID，已存在的运行历史继续指向原任务。用户可从桌面确认，也可在 Codex 中明确应用某个草稿。
- **功能地图**描述稳定的用户入口、操作步骤、预期行为和可复用检查。任务可以引用功能条目，从而复用项目已有的验证步骤。例如「从审核收件箱打开任务，播放此次运行的验证录像」。

## 运行何时结束，任务何时完成

设计采用 pstack 的做法，在执行前声明可检查的完成条件，再用真实入口验证交付。中文文章强调将反复出现的错误沉淀为 lint、测试和可复用验证，并让审核优先看证据。这里把每条验收标准关联到检查和证据，用户仍可展开完整 diff。 [pstack Verify and Ship](https://github.com/cursor/plugins/blob/main/pstack/docs/guide/06-verify-and-ship.md) · [《所有代码都是 Slop》演讲](https://www.youtube.com/watch?v=O_zcc6Xl12g)

1. **排队**时为本次尝试创建独立 `run_id`。保存任务版本、需求版本、规则版本、选中的 Skill 版本及验收标准。独立 Skill 保留目录快照，Plugin 提供的 Skill 记录插件版本和入口。重新执行创建新 Run，保留以前的结果与审核。
2. **执行**时记录项目当前分支、HEAD 和工作区，直接在项目目录修改。Worker 用 Git 树保存修改前后的工作区快照，包含未忽略的新文件。改动留在原工作区。验收在同一目录运行，并检查文件及分支仍与候选匹配。审核展示两个快照之间的 diff。若处理审核意见时改了代码，需要对新候选重跑验证。
3. **验证**时在候选上运行项目声明的检查，并把结果映射到验收项。CLI 任务保存命令、退出码和输出，界面任务保存用户路径、截图或录像，回归修复可保存修复前后的同一检查。检查由 Worker 采集结果和产物，Agent 解释保留在运行摘要中。项目可指定独立验证会话，其结果记录验证者和候选版本。无法执行的检查记录为未验证。
4. **审核**收件箱显示可以审核的运行，以及需要人工介入的失败或缺证运行。必需自动检查通过、证据齐全时可进入待通过队列。人工验收项由审核者在页面逐项确认。退回记录原因，重新执行后提交新的 Run。
5. **通过**时 Rust 校验审核针对的任务版本、候选版本和证据仍然一致。记录审核者、时间、意见、Run 和候选标识。任务版本由此获得已验收结论。后续重跑有自己的结果，用户可看到哪次交付被接受。改动任务验收条件会产生新版本，历史结论仍可追溯。Git 合入是用户之后的 Git 操作。

`Run` 阶段可用 `queued → executing → verifying → awaiting_review`，另有 `blocked`、`failed`、`cancelled`、`interrupted`。审核决策单独保存为 `approved` 或 `changes_requested`。应用从审核决策推导任务当前版本的验收状态。自动检查、证据和人工确认各自可查。

## 桌面端界面

项目侧栏切换项目。主区使用任务树、可筛选列表和详情面板，切换页面时保留项目与当前选择。

| 页面 | 默认展示与主要操作 |
| --- | --- |
| 项目概览 | 本地目录、仓库与基线、需求和基础文档、功能地图、缺失或已改动的来源。可打开和登记资料。 |
| 任务 | 清单和任务树，展开后查看需求来源、验收标准、最新 Run 和已通过 Run。可手动建任务、打开规划和选 Skill 执行。 |
| 拆分规则 | 查看规则正文与可检查字段，编辑后保存新版本。对选中需求预跑，查看新增与更新的任务，再应用草稿。 |
| 运行详情 | 按时间显示规划输入、Agent 执行、验证和审核。以验收项为行呈现检查结论、截图或输出、候选版本，并提供代码 diff、运行日志和重跑入口。 |
| 审核收件箱 | 一项对应一次 Run。列表显示任务、项目、缺失检查和候选版本。打开后先看验收证据，可逐项确认人工标准、通过或写明原因退回。 |
| Skills 与 Plugins | 创建、编辑或导入 Skill。显示 Codex 插件状态，提供安装卸载及来源。项目可以记住经常使用的 Skill。 |

## MCP、CLI 与 Codex Plugin

| 能力 | MCP 工具示例 | 应用操作 |
| --- | --- | --- |
| 项目资料维护 | `project_register`、`project_list`、`project_get`、`project_update`、`project_document_read` | 登记本地目录、读取基础资料、更新简介和文档索引。项目已有需求文件可由用户在编辑器或 Codex 中维护，重新读取时更新来源版本 |
| 需求转任务 | `plan_prepare`、`plan_preview`、`plan_apply` | 返回需求与规则版本，校验草稿并返回变更预览，按草稿 ID 应用 |
| 规则和任务维护 | `rule_list`、`rule_save`、`task_get`、`task_save` | 支持更新并携带预期版本，变更冲突时返回诊断 |
| 执行与追溯 | `run_enqueue`、`run_get`、`run_cancel` | 选择任务和 Skill、返回 Run ID、查看阶段、证据和审核结果 |
| 文档检查 | `docs_lint` | 返回文件、行号、规则编号和修复提示，供 Agent 修订 |

本地 CLI 提供等价的项目、规划、任务、运行和文档命令，可输出 JSON。Codex 可以直接注册 `task-flow mcp`，或安装包含 MCP 声明和流程 Skill 的 Codex Plugin。MCP 启动命令使用已安装的 Task Flow CLI，安装时确认 Codex 的启动环境能找到它，手动注册也支持绝对路径。用户当前 Codex 登录与安装配置仍由 Codex 持有。 [Codex MCP 配置](https://learn.chatgpt.com/docs/extend/mcp) · [Codex Plugin 打包](https://developers.openai.com/plugins/build/plugins)

MCP 请求落入 SQLite 的持久队列后立即返回 Run ID。调用方可带请求 ID 重试同一次入队。有意重跑使用新的请求 ID。关闭窗口时托盘继续处理。主动退出桌面应用会停止领取任务并结束在途运行。MCP 和 CLI 仍可读取、维护资料和排队，等桌面应用再次启动后领取。桌面和 CLI 从同一本机应用数据目录打开 SQLite，数据库通过事务约束同一个 Git 仓库的活动 Run。进程崩溃时保留工作区内的改动，恢复时记录中断。同一数据库由一个桌面 Worker 消费，桌面内部执行会话仅接受当前 Run 的任务上下文。审核通过入口在桌面端。

## SQLite 和项目 Markdown

SQLite 是应用写操作的权威状态。项目目录的 `.task-flow/` 保存带版本的 Markdown，可纳入 Git。现有需求文件保留在原处。原始日志、截图和视频默认存本地应用数据目录，运行 Markdown 保存引用和摘要。可导出附带证据的归档。 [Markdown 文件布局与 lint](./project-documents.md)

桌面、MCP、CLI 的写操作在同一 SQLite 事务提交记录和导出队列。导出器写临时文件后原子替换单个 Markdown。重启时重试未完成写入。外部编辑通过显式导入处理，导入前检查 schema、跨文件引用和基础版本。发现文件同时在外部与应用修改时，界面展示冲突，保留两份内容。运行和审核记录由应用生成；从归档恢复时校验候选及证据，原始执行日志随附带归档恢复。

## 实现路径

先在桌面手动建立一条叶子任务，用固定结果的测试适配器跑通 SQLite、运行日志、验证证据与人工审核。随后接真实 Codex、CLI/MCP、自定义拆分规则和完整的 Markdown 导入导出。每个切片的依赖、验收条件及所用 Skill 见[实现路线](./implementation-roadmap.md)。

## Lauren Tan 与 Matt Pocock 的开发方法

Lauren Tan 的演讲和 pstack 侧重把工程约束做成默认行为、可执行检查和可复查的运行证据。Matt Pocock 的技能侧重让人和 Agent 对齐需求、形成共享领域语言，并按可独立交付的纵向切片实现。两人的方法都要求缩短反馈时间、把规则收敛到清晰的接口，并在行为可观察的地方验证结果。 [Lauren Tan 演讲](https://ai.engineer/code/2026/talks/lauren-tan) · [pstack 验证指南](https://github.com/cursor/plugins/blob/main/pstack/docs/guide/06-verify-and-ship.md) · [Matt Pocock 技能库](https://github.com/mattpocock/skills)

### 在产品和本仓库中应用共同做法

| 共性 | Task Flow 产品 | 开发 Task Flow |
| --- | --- | --- |
| 先明确可观察的结果 | 拆分草稿引用需求章节，并给叶子任务写出预期行为和对应验证方式。需求有歧义时，规划对话根据所选规则提出具体场景。 | 用一个具体用户场景描述每个切片，用已有术语表标明「Run」「候选变更」和「审核」的含义。 |
| 让业务约束进入代码 | 桌面操作与 MCP 请求共用 Rust 核心。父任务环、过期候选和缺失证据由校验返回明确原因。 | 在共享核心的操作接口验证关键状态转换，通过文档 lint 检查固定格式。界面、CLI 和 MCP 复用诊断。 |
| 尽早获得可重复的反馈 | 功能地图保存实际入口、步骤和预期结果。Run 保存候选版本和每条验收项的证据，审核页可以逐项复查。 | 按贯穿真实入口的切片开发。先让一条任务从 CLI/MCP 入队，在桌面看到证据并人工通过，再扩展到更多验证类型。 |
| 把返工原因沉淀成检查 | 退回原因随 Run 保存。能机械判断的问题可反馈到对应项目的检查或 lint，验收语义变化则更新需求或拆分规则。 | 例如发现旧候选仍可被通过，就在共享核心补一个回归用例。诊断说明冲突的候选版本，反馈达到桌面和 CLI。 |

CLI/MCP 切片的体验是「通过 Codex 排队一条任务，桌面审核这个 Run」。重试同一次入队请求应返回原 Run ID。旧证据归档在原候选，新候选必须取得自己的检查结果。在 CLI/MCP 和共享核心的公开接口验证这些条件，再用桌面走一次真实审核，把操作与结果存为证据。

### 由用户选择的取舍

| 决策 | Matt 的侧重点 | Lauren 的侧重点 | 对 Task Flow 的影响 |
| --- | --- | --- | --- |
| 需求拆分前投入多少澄清 | 通过对话追问歧义，写下术语和难逆转的决策，再拆成带依赖的纵向切片。 | pstack 允许从清楚的目标和验证条件直接开工，也提供计划流程。 | 可把默认拆分规则设为「先澄清再生成」或「先生成草稿，在预览时澄清」。前者在歧义较多时减少返工，后者能更快看到具体任务。 |
| 日常开发以哪个反馈回路为主 | 在事先约定的接口写出会失败的行为测试，再实现使测试通过。 | 让 Agent 操作真实的应用、CLI 或服务，并带回与实际交付物关联的证据。 | 可决定常规任务默认记录红绿测试、真实运行证据，或两者兼有。红绿记录可复用为回归保护，运行证据便于用户复核交付。 |
| 审核首屏突出什么 | `code-review` 对照需求与仓库标准检查变更。 | pstack 引导先看可复现的行为证据，交付阶段可安排独立验证。 | 可先展示验收证据，也可先展示需求与代码变更的对应关系。两种布局都保留证据、diff 和人工通过。 |
| 哪些判断值得写进文档 | 用术语表保存领域语言，用 ADR 保存难以从代码理解的取舍。 | 把能机械判断的规则优先固化到代码和检查，给需要判断的内容保留简短说明。 | 术语、决策理由和运行证据适合保留在 Markdown。格式、引用和状态转换由程序检查。项目可自行决定规格细化到什么程度。 |
| 要把多少约定升级为强制约束 | 用深模块的小接口集中业务规则，在可观察的接口测试。 | 对经常用错的导入、目录位置或调用方式，通过框架和 lint 限制。 | 可以先圈定会造成状态错误的约束，或进一步把稳定的前端依赖规则纳入 lint。约束范围越广，维护成本越高。 |

这些取舍由用户决定。上文的证据优先界面是一个设计候选。任务验收由用户在桌面端执行。 [Matt Pocock 技能库](https://github.com/mattpocock/skills) · [Lauren Tan 演讲](https://ai.engineer/code/2026/talks/lauren-tan) · [pstack 验证指南](https://github.com/cursor/plugins/blob/main/pstack/docs/guide/06-verify-and-ship.md)
