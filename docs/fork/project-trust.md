# 项目信任与会话默认权限

范围：本 fork 的本地 TUI 会话。日期：2026-12-16；工作区版本：`0.178.0`。
关键词：项目输入、信任、Git、projectless、workspace-write、首次引导。

## 当前契约

是否需要授权加载项目文件，与会话默认使用什么权限分别判断。
项目指令、可自动调用的仓库 skills、项目配置、hooks、MCP 和命令规则等输入由服务端发现。
没有相关输入的本地目录无需信任提示，也不因为获得默认可写权限而保存信任决定。
这同时适用于普通目录、普通 Git 仓库和只有空项目配置的仓库。

服务端 `config/read` 在指定 cwd 并包含配置层时返回 `hasProjectTrustInputs`。
这是 fork 在响应顶层传递的可选布尔值。公开的 JSON Schema、TypeScript 和两套预生成导出沿用上游定义。
需要读取该扩展的客户端可在本地将响应类型扩展为 `ConfigReadResponse & { hasProjectTrustInputs?: boolean }`。
配置内容中的同名键不能代替服务端的判断，也不能用客户端的本地文件推断远端工作区。

TUI 使用明确的 `false` 为无项目输入的本地目录选择 `workspace-write` 和现有的 granular 审批默认值。
服务端未提供该字段时，保留原有的 projectless 发现条件。
已保存的信任决定、显式权限或审批设置、管理员限制和远端执行继续按各自配置处理。
Windows 仍需先准备沙箱，不能在沙箱未就绪时直接启用默认写入。

首次运行界面取决于本次启动是否需要首次引导，不再通过项目是否保存过信任决定判断。
在无需保存信任的目录中反复启动，不应因此反复显示首次运行欢迎内容或抑制模型引导提示。

## 证据与核对入口

- [核心输入发现](../../codex-rs/core/src/config/project_trust.rs) 与 [服务端判定](../../codex-rs/app-server/src/request_processors/project_trust.rs) 分别处理项目文件和仓库技能。
- [协议测试](../../codex-rs/app-server-protocol/src/protocol/v2/project_trust_tests.rs) 核对字段缺失、真、假和配置同名键。
- [`config_update.rs`](../../codex-rs/tui/src/config_update.rs)：保留服务端的项目输入判定。
- [`projectless.rs`](../../codex-rs/tui/src/projectless.rs)：本地无项目输入目录的默认权限及配置保护条件。
- [`lib.rs`](../../codex-rs/tui/src/lib.rs)：首次引导与启动状态。
- [`projectless_tests.rs`](../../codex-rs/tui/src/app/tests/projectless_tests.rs)：实际配置读取、线程启动与会话切换回归。

在项目约定的远端构建环境运行：

```sh
python3 .cache/remote-dev/remote-dev.py test -p codex-app-server-protocol --lib -E 'test(project_trust_hint) | test(schema_fixtures_match_generated) | test(precomputed_exports_match)'
python3 .cache/remote-dev/remote-dev.py test -p codex-tui --lib projectless
python3 .cache/remote-dev/remote-dev.py test -p codex-tui --lib inputless_git_repositories
python3 .cache/remote-dev/remote-dev.py test -p codex-tui --lib project_trust_prompt_requires_workspace_content
```

限制：默认权限不等于允许加载以后新出现的项目输入，也不构成永久信任。
测试中的 Windows 分支不能替代 Windows 宿主上的实际沙箱验证。
