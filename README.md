# Task Flow

Task Flow 在本机管理 Git 项目的需求、任务、候选提交与人工审核。桌面、CLI 和 MCP 共用 SQLite，项目记录同步到项目根目录的 `.task-flow/`。

## 启动

安装 Node.js、pnpm、Rust、Git 和对应平台的 [Tauri 依赖](https://v2.tauri.app/start/prerequisites/)。从仓库根目录运行：

```sh
pnpm install --frozen-lockfile
pnpm dev
```

可选「试用演示项目」，在独立仓库体验检查证据、代码差异、人工通过和重跑。真实运行使用本机 Codex CLI 的登录和配置。若桌面找不到 CLI，可在启动时用 `TASK_FLOW_CODEX` 指定 Codex 可执行文件。桌面、CLI 和 MCP 都可通过 `TASK_FLOW_DATA_DIR` 共用一个指定的数据目录。

自动检查是参数数组，第一项为可执行文件。检查从固定候选提交启动。检查进程可将 `screenshot.png`、`screenshot.jpg`、`video.mp4` 或 `video.webm` 写入 `TASK_FLOW_EVIDENCE_DIR`，Worker 会收录这些文件和命令输出。

## CLI 与 Codex

```sh
cargo install --path crates/task-flow-cli --locked
task-flow --help
codex mcp add task-flow -- task-flow mcp
```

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
