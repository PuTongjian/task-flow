# Task Flow 实现路线

技术方案采用 Tauri 2 + React、TypeScript、Vite、shadcn/ui 和 Tailwind CSS v4，后端采用 Rust + Tokio 和 SQLite + SQLx。仓库使用 pnpm 和 Cargo 两个 workspace。桌面 Rust、CLI 和 MCP 复用 `task-flow-core`。本机 Codex App Server 作为 Agent 执行入口。 [架构与目录](./desktop-architecture.md) · [持久化格式](./project-documents.md)

## 按可验证的纵向切片开发

| 切片 | 依赖 | 交付与验收 |
| --- | --- | --- |
| 0. 初始化 workspace | 无 | 建立前端、Tauri 壳、Rust 核心、CLI 和工程脚本的构建入口。仓库根目录能启动真实桌面窗口，Rust workspace 能通过构建检查。顺手确认本机能启动 Codex App Server，记录登录状态。 |
| 1. 手动任务与人工审核 | 0 | 登记一个测试 Git 项目，建一条叶子任务。用固定结果的测试适配器产出一个候选及检查结果，经 SQLite 保存后在桌面验收。通过核心接口验证缺证时拒绝审核通过、重跑保留原 Run，退出重开仍可读取历史记录。将任务、运行和审核记录导出为首批 Markdown。 |
| 2. 真实 Codex 执行 | 1 | 用户选一个自定义 Skill，Worker 在独立 worktree 调起 Codex，并将事件、候选提交和验证结果送入同一审核页。在测试仓库确认实际选中的是该 Skill 版本，且候选 diff 涵盖这次交付。验证关窗口继续执行、主动退出停止、重启后显示历史。 |
| 3. Codex 对话入口 | 2 | 用 clap 提供 CLI，用 `rmcp` 暴露 stdio MCP。Codex 可维护项目资料、按 ID 查询任务、入队和回查证据。用真实 MCP 调用确认一个请求重试返回原 Run ID，用户发起重跑取得新 Run ID。人工审核通过仍由桌面写入。 |
| 4. 需求拆分 | 3 | 在桌面或 Codex 中登记需求，创建和版本化自定义拆分规则。Agent 生成结构化草稿，用户预览变更后应用。过期草稿返回冲突。重新拆分时，草稿明确关联的现有任务保留原 ID 和运行历史。支持多个清单和任意深度的子任务，执行入口先放在叶子任务。 |
| 5. Markdown、文档 lint 与归档 | 4 | 项目、清单、规则、功能、任务、Run 和审核记录随对应功能逐步输出到 `.task-flow/`。本切片补齐带版本的导入、冲突提示和证据归档。验证无效父任务、失效证据引用和外部修改冲突都有稳定诊断。桌面、CLI、MCP 与 CI 共用同一校验入口。 |
| 6. Codex Plugin 与发布验收 | 5 | 提供可安装的 Task Flow Plugin，打包 MCP 声明和使用产品的流程 Skill，覆盖桌面端对用户 Skills 和 Codex Plugins 的管理。用已安装客户端完成需求拆分、执行和审核，并导出一份能复查的记录。 |

切片 1 的验证用例从真实业务接口开始。创建任务、排队、验证、通过与重跑可由桌面串起来演示。固定结果的测试适配器让关键状态的回归测试无需外部登录。切片 2 验收真正的 Codex App Server 进程、Skill 入口和 Git 产物。开始桌面运行验证时，用独立的测试仓库与 SQLite 数据目录保留可复现的初始状态。

## Matt Pocock 的 Skill

| 何时使用 | Skill | 在 Task Flow 中的产出 |
| --- | --- | --- |
| 定下关键行为 | `grill-with-docs`，配合 `domain-modeling`、`codebase-design` | 用缺失证据、同请求重试、候选过期等具体情境厘清规则。确认的术语写入 `GLOSSARY.md`，难逆转的决策写入 ADR。共享核心提供能通过桌面和 MCP 使用的业务接口。 |
| 从设计进入开发 | `to-spec` → `to-tickets` | 将已确认设计写为规格，再拆成可独立演示的工单，每张工单标出验收标准和真实前置依赖。使用 Matt 的发布流程时，先按 `setup-matt-pocock-skills` 配置 issue tracker。 |
| 实现每个切片 | `implement`，搭配 `tdd` 和 `code-review` | 在业务接口先复现缺证仍能通过等错误，再写最小实现。审核对照规格与仓库标准，并结合真实运行的证据。 |
| 一批切片完成后 | `retro` | 查找哪个错误值得变成测试、lint 或更清楚的模块接口，哪些问题来自术语、导航或工具。 |

[Matt Pocock 技能库](https://github.com/mattpocock/skills)

## Lauren Tan 的 pstack Skill

| 何时使用 | Skill | 在 Task Flow 中的产出 |
| --- | --- | --- |
| 首条流程可以运行后 | `create-verification-skill` | 为本仓库制作 `verify-task-flow`，写明启动、健康检查、操作、留证和清理步骤。功能地图先覆盖手动任务到人工审核，再补真实 Codex 和 MCP 入口。 |
| 每个切片提交审核前 | `principle-prove-it-works` | 执行真实命令或桌面路径。审核切片记录进入审核页的操作和结果。MCP 切片记录工具调用结果与同一个 Run ID。产物和检查结果对应实际候选。 |
| 验证入口或行为变化时 | `maintain-verification-skill` | 重走功能地图的真实路径，更新已变化的帮助脚本、入口和证据要求。 |
| 同类错误再次出现时 | `correct` | 将可机械发现的问题固化到架构、类型、lint 或回归测试。用旧失败案例确认检查确实能发现问题。 |

[pstack 验证流程](https://github.com/cursor/plugins/blob/main/pstack/docs/guide/06-verify-and-ship.md) · [pstack Skill 清单](https://github.com/cursor/plugins/blob/main/pstack/README.md) · [Lauren Tan 演讲](https://ai.engineer/code/2026/talks/lauren-tan)

本仓库的 `verify-task-flow` 用于开发和验证软件本身。沿用 pstack 的方法，在 Codex 环境下放入 `.agents/skills/verify-task-flow/`。`plugins/task-flow-codex/skills/task-flow/` 随产品分发，用于辅助用户在 Codex 中操作 Task Flow。用户在一次 Run 中选择的项目 Skill 则作为本次运行输入保存版本。 [Codex 目录约定](https://learn.chatgpt.com/docs/build-skills)
