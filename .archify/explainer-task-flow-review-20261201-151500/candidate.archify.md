# Task Flow 如何把需求变成可审核的交付 {#task-flow}

桌面端和 Codex 共用项目与任务。每次运行产出固定候选和验证证据，由用户在桌面审核。

- 拆分规则和验收标准随任务版本保存。
- 审核结果绑定本次运行的候选提交。
- 项目记录可随 Markdown 归档迁移。

@answer scope="桌面、Codex MCP、项目文档与运行审核"
@meta locale=zh-CN
@source pstack title="pstack 验证与交付" url=https://github.com/cursor/plugins/blob/main/pstack/docs/guide/06-verify-and-ship.md
@source talk title="《所有代码都是 Slop》演讲" url=https://www.youtube.com/watch?v=O_zcc6Xl12g

## 从需求到人工通过 {#flow}

@workflow id=delivery-flow title="需求、验证与审核"
| role frontend | 用户操作 |
| role backend | 应用流程 |
| role external | Codex 执行 |
| brief | 需求与拆分规则 | frontend |
| tasks | 确认任务草稿 | frontend |
| run | 运行并固化候选 | external |
| verify | 验证验收项 | backend |
| review | 人工审核 | frontend |
| brief > tasks | |
| tasks > run | |
| run > verify | |
| verify > review | 检查与证据 |

应用先明确每项验收标准，再用真实入口验证候选。例如界面任务记录操作步骤和录像，CLI 任务记录命令、退出码和实际输出。[](source:pstack)

## 审核页看到什么 {#review-ui}

| 区域 | 用途 |
| --- | --- |
| 审核收件箱 | 按项目和状态找到运行，查看缺证或失败的检查。 |
| 验收与证据 | 逐项查看预期行为、检查结果及相应证据。 |
| 代码与历史 | 展开候选 diff、日志、输入快照和以前的运行。 |
| 批准或退回 | 通过时记录对应候选，退回时保存意见。 |

把可复现的行为证据放在首屏。审核者可以沿着功能地图重走用户路径。[](source:talk)

## 桌面和 Codex 如何共用数据 {#entries}

| 入口 | 工作 |
| --- | --- |
| Tauri 桌面 | 管理项目、任务树、拆分规则和运行。人工审核在这里完成。 |
| CLI 与 MCP | 维护项目资料、应用任务草稿、排队运行、读取证据和状态。 |
| Codex Plugin | 安装 MCP 接入声明和流程 Skill。 |
| Rust 共享核心 | 统一规则、状态流转、文档校验和 SQLite 事务。 |

桌面关闭窗口后继续处理队列。主动退出后，Codex 可维护资料和排队，桌面重启时开始处理。

## 项目记录如何落盘 {#records}

SQLite 管理实时状态和写入。项目 Markdown 保存项目、清单、任务、规则版本、运行和审核。文档 lint 检查结构、任务树、证据引用及审核条件。

截图、录像和完整日志通过产物 ID 查找。归档可附带原始证据，便于在另一台机器复核。
