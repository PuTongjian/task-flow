# 桌面端由 Tauri 和 Rust 管理任务执行

采用 Tauri 2 搭配 React 和 Rust。Rust 管理 SQLite、运行队列和 Git 工作目录。关闭窗口后继续处理队列，主动退出时停止。首版通过 Codex App Server 按路径为每次运行显式选中 Skill，并接收会话、执行及中断事件。插件管理和任务执行共用用户现有的 Codex 配置和登录，安装与移除通过现有 Codex CLI 完成。

桌面、CLI 和 MCP 的共享核心与存储职责见[后续架构决策](0003-shared-core-and-project-records.md)。

[Tauri 前端通信](https://v2.tauri.app/develop/calling-frontend/) · [Codex App Server](https://learn.chatgpt.com/docs/app-server#skills) · [Codex 插件命令](https://learn.chatgpt.com/docs/developer-commands?surface=cli)
