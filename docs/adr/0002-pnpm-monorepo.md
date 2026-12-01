# pnpm Monorepo 管理桌面应用和工程脚本

桌面应用放在 `apps/desktop/`，仓库工程脚本放在 `scripts/`，两者作为私有 workspace 包共用 pnpm 锁文件。工程脚本独立声明依赖，根目录提供开发和构建命令。桌面包保留 Tauri 的前端和 Rust 目录布局，组件和主题随桌面包维护，便于以一个应用为单位构建和发布。

[pnpm workspace](https://pnpm.io/workspaces) · [Tauri 项目结构](https://v2.tauri.app/start/project-structure/)
