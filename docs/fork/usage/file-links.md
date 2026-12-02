# 对话文件链接

范围：本 fork 的 Codex CLI TUI。核对日期：2026-12-02；上游基线：`rust-v0.173.0`。

对话中的 Markdown 文件引用会显示绝对路径和已有的行列号。相对路径以该条消息所属工作目录为基准。缺少工作目录时保留原路径。内置文档查看器可用时，点击链接仍会打开内置查看器。

如果希望交给宿主编辑器，在 `~/.codex/config.toml` 的 `[features]` 段设置 `tui_workspace = false`。这也会关闭工作区侧栏。也可以临时覆盖这项配置。

```bash
codex -c 'features.tui_workspace=false'
```

本地工作区默认根据 `TERM_PROGRAM` 识别编辑器。支持的值为 `vscode`、`vscode-insiders`、`cursor`、`windsurf` 和 `zed`。可在集成终端运行 `printenv TERM_PROGRAM` 核对实际值。显式配置 `file_opener` 会覆盖自动检测。设置 `file_opener = "none"` 可关闭 Codex 生成的编辑器 URI，路径仍可复制或交给终端自己的路径识别。

自动检测到 Zed 或显式设置 `file_opener = "zed"` 时，本地文件链接统一使用 `file:///绝对路径:行:列`（没有行列号时省略后缀），路径中的空格、`#` 和中文按 URI 编码。这与运行在哪个终端无关。其他编辑器仍使用各自的编辑器 URI。

Zed 的原生文件链接由终端处理：Windows/Linux 使用 Ctrl+点击，macOS 使用 Cmd+点击。Codex 输出 OSC 8 文件链接，但不将这类文件引用登记为自行打开的点击目标，也不调用 `zed` CLI 或系统打开器。普通点击仍用于 TUI 的选择等交互。内置文档查看器启用时保留内置文件导航；生成的 HTML 预览等受信任产物保留原有打开流程。

其他编辑器的 URI 仍交给系统打开器：Linux 使用 `xdg-open`，macOS 使用 `open`，Windows 使用 PowerShell `Start-Process`。本地文件路径不能套用这一流程：Linux/WSL 的 `xdg-open` 可按 MIME 类型选择默认应用，而不是当前编辑器；它也会将 `:行:列` 当作文件名的一部分。

Zed 终端默认启用 `terminal.open_links_in_mouse_mode`，允许在 TUI 捕获鼠标时接管链接手势。如果用户关闭了这项设置，需要重新启用，或按住 Shift 绕过终端鼠标报告后再使用链接手势。Codex 无法把已经接收到的点击重新发送给终端。Zed 的 `zed://file/...` scheme 确实存在，但走宿主本地文件解析，URL 本身没有指定 WSL 发行版和用户；终端中的 `file://` 路径导航可以沿用当前远程项目上下文。

实现依据为 Codex 的 `TerminalHyperlink::interaction_destination`、`reader_destination`，以及 Zed 的 `Terminal::mouse_down`、`mouse_up`、`process_hyperlink`。2026-12-02 在 Windows Zed 1.30.2（`610ea4b8`）+ WSL 环境中，已由用户确认两个项目内的原生文件链接均可通过 Ctrl+点击打开，OSC 8 使用 BEL 或 ST 结束均可。路径解析依据 Zed 项目的本地或远程连接属性，而非仅由 shell 环境决定。Codex 回归测试覆盖链接输出和点击分发；包含修复的新构建仍需验证完整的桌面点击流程。

如果终端中间层改写了 `TERM_PROGRAM`，且 Codex 无法识别编辑器，就只显示路径。远端工作区和 SSH 终端保留路径和可用的内置预览，避免把远端路径交给本机编辑器。

[配置定义](../../../codex-rs/config/src/types.rs) · [链接处理](../../../codex-rs/tui/src/terminal_hyperlinks.rs) · [点击处理](../../../codex-rs/tui/src/app/history_ui.rs)

## 验证

回归检查覆盖编辑器选择、URI 编码、行列号、终端 OSC 8 链接保留、普通及 Ctrl 点击的目标分发、内置文档导航、系统打开器参数和受信任产物。
在项目约定的远端构建环境运行：

```bash
python3 .cache/remote-dev/remote-dev.py test --offline -p codex-tui --lib \
  -E 'test(history_ui) | test(markdown) | test(terminal_hyperlinks) | test(file_link) | test(document_link) | test(file_citation) | test(spoken_artifacts) | test(pager_overlay) | test(thread_links)'
python3 .cache/remote-dev/remote-dev.py exec -- rustfmt --edition 2024 --check \
  codex-rs/tui/src/terminal_hyperlinks.rs codex-rs/tui/src/terminal_hyperlinks_tests.rs \
  codex-rs/tui/src/app/history_ui.rs codex-rs/tui/src/app/history_ui_tests.rs
```

系统文件关联及 Zed/WSL 桌面的实际点击效果需在对应环境验证。
