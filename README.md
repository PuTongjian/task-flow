# Task Flow

Task Flow 在本机管理 Git 项目的需求、任务、候选差异与人工审核。桌面、CLI 和 MCP 共用 SQLite。每个项目的任务记录和托管文件存放在应用数据目录的 `projects/<项目 ID>/` 下。

## 启动

安装 Node.js、pnpm、Rust、Git 和对应平台的 [Tauri 依赖](https://v2.tauri.app/start/prerequisites/)。从仓库根目录运行：

```sh
pnpm install --frozen-lockfile
pnpm dev
```

可选「试用演示项目」，在独立仓库体验检查证据、代码差异、人工通过和重跑。真实运行使用本机 Codex CLI 的登录和配置。若桌面找不到 CLI，可在启动时用 `TASK_FLOW_CODEX` 指定 Codex 可执行文件。桌面、CLI 和 MCP 都可通过 `TASK_FLOW_DATA_DIR` 共用一个指定的数据目录。

在「项目概览 → 项目文件」维护 Markdown、JSON 和脚本。托管文件可用 `task-flow:<相对路径>` 登记为需求资料，也可在检查命令中引用。来自桌面、CLI 或 MCP 的已预览草稿可在「拆分规则 → 待确认草稿」打开。

自动检查是参数数组，第一项为可执行文件。Worker 在入队时固定命令显式引用的托管文件，在当前项目目录执行。新运行通过 `TASK_FLOW_BASELINE_TREE` 和 `TASK_FLOW_CANDIDATE_TREE` 提供两个快照，可用 `git diff "$TASK_FLOW_BASELINE_TREE" "$TASK_FLOW_CANDIDATE_TREE"` 查看本次改动。`TASK_FLOW_BASELINE` 仍提供起始提交。检查进程可将 `screenshot.png`、`screenshot.jpg`、`video.mp4` 或 `video.webm` 写入 `TASK_FLOW_EVIDENCE_DIR`，Worker 会收录这些文件和命令输出。

## CLI 与 Codex

```sh
cargo install --path crates/task-flow-cli --locked
task-flow --help
codex mcp add task-flow -- task-flow mcp
```

在任务详情点击「复制执行提示词」，可将当前任务交给本机 Agent。提示词包含对应的项目 ID、任务 ID 和数据目录。Agent 通过 `task get` 获取当前版本，使用 `run start` 获取项目目录，在当前分支直接修改文件。改动保留在工作区，无需暂存或提交。完成后用 `run submit` 记录候选快照，交给桌面 Worker 验证。`run fail` 记录执行失败，`run get` 查看进度和结果。待审核的交付由用户在桌面端确认。

也可通过本仓库的本地 Marketplace 安装产品 Skill 和 MCP。安装前，请确认启动 Codex 的环境能通过 `PATH` 找到 `task-flow`。

```sh
codex plugin marketplace add .
codex plugin add task-flow@task-flow-local
```

## 验证与打包

```sh
pnpm check
pnpm test
pnpm verify
pnpm bundle
```

[项目架构](docs/desktop-architecture.md) · [项目文档格式](docs/project-documents.md) · [桌面验收步骤](.agents/skills/verify-task-flow/SKILL.md)
