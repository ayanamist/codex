# 桌面通知

适用于工作区版本 `0.174.0` 中的 Codex CLI 交互界面。记录日期为 2026-12-04。

默认配置会在回合完成、请求审批或提问等事件前检查终端焦点。保持自动选择通知方式，或在 `config.toml` 中调整如下设置。

```toml
[tui]
notifications = true
notification_method = "auto"
notification_condition = "unfocused"
```

将 `notification_condition` 设为 `"always"` 可在终端获得焦点时也发送通知。显式指定 `"bel"`、`"osc9"` 或 `"osc777"` 可选择相应的终端通知方式。

[回合完成通知的摘要逻辑](../../../codex-rs/tui/src/chatwidget/notification_preview.rs)会先将回复中的 Markdown 转为纯文本，再合并空白并按原有的 200 字素限额截取摘要。摘要保留正文、代码内容、链接显示文字及图片替代文字，去除标题、强调、链接地址和代码围栏等格式语法；块和表格单元格之间以空格分隔。没有可显示正文时使用 `Agent turn complete`。此处理适用于原生和 OSC 通知；审批请求中的命令保留字面内容。

| `auto` 下的本地会话 | 通知方式 |
| --- | --- |
| Windows 上的 Windows Terminal | Windows Toast，通知标题为 Codex，发送者使用系统自带的 Windows PowerShell 标识 |
| WSL 中的 Windows Terminal | 通过 WSL interop 调用 Windows PowerShell，将 Toast 发到 Windows 宿主 |
| VS Code 集成终端（Windows、WSL、macOS、Linux） | OSC 9，由 Terminal Notification 扩展接收并显示通知 |

VS Code 需要安装并启用 Terminal Notification 扩展；Codex 不再为 VS Code 直接调用系统通知。`auto` 在识别到 VS Code 时使用 OSC 9，也可显式设置 `notification_method = "osc9"`。扩展同时支持 OSC 777；设置 `notification_method = "osc777"` 时会额外发送固定标题 `Codex`。显式指定通知方式会绕过原生后端；同时使用 Windows Terminal 时，建议保留 `auto`，或仅在 VS Code 的启动参数中覆盖通知方式。

其他终端、检测到的 SSH 会话和无桌面会话继续使用原有的自动选择规则。WSL 需要可用的 Windows interop，以及从可信系统目录可访问的 Windows PowerShell。自动选中系统通知后，发送失败会写入 TUI 日志，后续事件仍可重试。横幅是否可见由系统通知设置决定。

运行 `/config` 并选择 **Test notification**，可手动确认宿主桌面是否收到横幅。路由回归测试可在 `codex-rs` 目录运行以下命令。

```sh
cargo test -p codex-tui --lib notifications::
cargo test -p codex-tui --lib chatwidget::notifications::tests::
```

通知后端负责自动选择传输方式，系统通知模块负责后台发送。[TUI 通知后端](../../../codex-rs/tui/src/notifications/mod.rs) · [系统通知发送](../../../codex-rs/tui/src/notifications/native.rs)

Windows 发送者标识使用 Microsoft 示例中的系统 PowerShell 标识。WSL 识别使用 Windows Terminal 的会话变量；已识别的其他终端不会被这些变量覆盖。[Microsoft 的 PowerShell Toast 示例](https://learn.microsoft.com/en-us/intune/device-management/tools/ref-remediation-scripts) · [Windows Terminal 会话变量](https://github.com/microsoft/terminal/blob/main/src/cascadia/TerminalConnection/ConptyConnection.cpp)
