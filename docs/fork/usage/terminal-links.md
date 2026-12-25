# 终端链接

范围：本 fork 的 TUI 链接点击。核对日期：2026-12-04；工作区版本：`0.174.0`。这些约定描述源码行为，已安装的 CLI 需要包含相应修改。

## 普通点击

在 Codex 对话区域中，普通单击链接会由 Codex 在鼠标松开时打开；无需按 Ctrl。拖动产生选区时不会打开链接。该行为适用于交互式对话视图；终端自身的历史滚动区域由终端管理。

## Noctty 中打开本地文件

2026-12-18，版本 `0.179.0`。在全屏对话中，启用 `[features]` 下的 `tui_workspace` 后，普通单击受支持的本地文件链接可打开侧边栏。用 `codex features list` 检查开关，也可以用 `codex --enable tui_workspace` 临时启用。关闭工作区或使用终端原生滚动模式时，侧边栏不可用。

[Noctty 的 Win32 链接检查](https://github.com/amanthanvi/noctty/blob/1f9dd76422c72a2a70a8dfd199d6a8e29c80a3cc/src/apprt/win32/app.zig#L11166-L11191)拒绝 `vscode://` 等编辑器协议。它默认设置 [`TERM_PROGRAM=ghostty`](https://github.com/amanthanvi/noctty/blob/1f9dd76422c72a2a70a8dfd199d6a8e29c80a3cc/src/termio/Exec.zig#L1061)，并通过 WSLENV 传入 WSL。因此，[文件链接渲染](../../../codex-rs/tui/src/terminal_hyperlinks/editor.rs)在 Windows 或 WSL 中识别到 Ghostty 时保留内部预览，省略编辑器 OSC 8 链接。此判断也会影响在这些环境中同样标识为 Ghostty 的其他终端。网页链接不受此限制。

在 Noctty 的本地全屏对话里，普通单击打开侧边栏，**Ctrl+单击** 直接在 `file_opener` 指定的编辑器中打开文本文件。两种操作都需要启用 `tui_workspace`。按下 Ctrl 和鼠标左键时，Codex 使用来源会话的工作目录、文件路径及起始行列启动编辑器，不需要先打开预览。也可以在文本预览中按 `o`。

[点击处理](../../../codex-rs/tui/src/app/owned_transcript.rs)在禁用编辑器、远端工作区或本地桌面不可用时沿用预览操作。[编辑器启动逻辑](../../../codex-rs/tui/src/app/sidebar_document/opener.rs)会检查文件身份和文本内容，直接打开受本地文本快照的 8 MiB 限制。文件不可编辑、已被替换或启动失败时，Codex 显示错误。

可在 `codex-rs` 下运行 `TERM_PROGRAM=ghostty RUST_MIN_STACK=33554432 cargo test -p codex-tui --lib -- terminal_hyperlinks::editor transcript_view::input::tests app::sidebar_document app::link_hover`，分别检查链接目标和鼠标事件。真实终端中的点击与编辑器启动仍需交互验证。

## VS Code 修饰键点击

在 VS Code 集成终端中，Ctrl/Cmd+点击屏幕上实际带有 OSC 8 标记的链接，由终端负责打开。Codex 消费终端转发的同一次按下和释放事件，避免再次打开地址。普通点击继续由 Codex 处理；没有 OSC 8 标记的内部文档或会话链接继续走程序内导航。

终端识别是启发式检测；未识别为 VS Code 时，保留 Codex 的修饰键点击处理。自动测试覆盖事件归属、宽字符命中、普通点击和拖选；真实 VS Code 的终端事件及桌面打开结果还需要交互验证。

实现与证据：

- [`app/link_hover.rs`](../../../codex-rs/tui/src/app/link_hover.rs)：依据最后绘制的 OSC 8 链接范围判断点击归属。
- [`app.rs`](../../../codex-rs/tui/src/app.rs)：在控件输入分发前消费终端拥有的点击。
- [`input.rs`](../../../codex-rs/tui/src/transcript_view/input.rs) 和 [`input_tests.rs`](../../../codex-rs/tui/src/transcript_view/input_tests.rs)：普通单击在松开时激活链接，拖选不激活。

验证命令（编译环境遵循本机 `.cache/development-machine.md`）：

```bash
python3 .cache/remote-dev/remote-dev.py test -p codex-tui --lib \
  -E 'test(app::link_hover) | test(transcript_view::input::tests)'
git diff --check
```

## 在编辑器中打开 sidebar 文件

聚焦本地文本预览后，按 `o` 或点击 `open in editor` 使用 `file_opener`。搜索、选区、路径展示和链接选择期间不接管输入。阅读快捷键优先。成功预览且能核验文件身份的本地文本可用指定编辑器打开，即使扩展名不在系统查看器白名单内，或文件带有可执行权限。原生 Windows 仍限制可预览的文件类型。工作区 diff 不提供编辑器操作。非文本文件在支持的平台沿用系统查看器。WSL 不提供 Portal 查看操作。

- `vscode`（默认）：执行 `code --reuse-window <来源会话工作目录> --goto <文件[:行[:列]]>`。
- `vscode-insiders`：使用 `code-insiders`，参数相同。
- `cursor`、`windsurf`：分别调用 `cursor`、`windsurf`，与 VS Code 使用相同参数，同时传递来源会话工作目录、文件和起始行列。
- `none`：隐藏文本预览的编辑器操作，仍可按 `f` 定位。

各编辑器接收的目录来自打开该文件的来源会话，不使用文件父目录或 TUI 启动目录代替。参数独立传递，支持包含空格和 shell 特殊字符的路径。命令在 TUI 所在环境执行；WSL 使用该环境 PATH 中对应的编辑器命令。调用需要对应命令可用，启动失败会显示错误。支持内嵌 app-server 和本机 daemon。远端 app-server / Cloud 文件没有到本地编辑器的路径映射，暂不支持此操作。

实现依据：[`sidebar_document.rs`](../../../codex-rs/tui/src/app/sidebar_document.rs) 处理焦点与交互模式，[文件操作](../../../codex-rs/tui/src/app/sidebar_document/path_actions.rs) 处理编辑和定位快捷键；[`opener.rs`](../../../codex-rs/tui/src/app/sidebar_document/opener.rs) 构造编辑器命令及参数；[`local_settings.rs`](../../../codex-rs/tui/src/local_settings.rs) 读取并重载客户端 `file_opener`。自动测试核对四种编辑器的参数与路径传递、禁用配置、配置重载和快捷键归属；真实桌面启动仍需交互验证。

## 在文件管理器中定位 sidebar 文件

2026-12-18，版本 `0.179.0`。本地单文件预览中按 `f` 或点击底部定位操作。Windows 使用 Explorer，macOS 使用 Finder。[Linux 实现](../../../codex-rs/tui/src/sidebar_file/linux.rs) 优先使用 Desktop Portal。WSL 跳过 Portal，直接调用用户会话的 `org.freedesktop.FileManager1.ShowItems`。普通 Linux 在 Portal 接口缺失或版本过低时也使用此接口。没有文件管理器服务时，`xdg-open` 只能打开父目录。身份检查失败、请求取消或超时后不会再次发起定位。

WSL 要在 Explorer 中选中文件，需要本机提供将 FileManager1 请求转交 Explorer 的服务，并启用 Windows 互操作。Codex 不安装该服务。文件操作要求直连本地终端，SSH 和终端复用器等环境可能隐藏操作。

### 在新 WSL 环境中安装 FileManager1 和配置默认应用

以日常使用的 WSL 用户运行[安装脚本](../../../scripts/install/wsl-file-manager/install.py)，无需 sudo。可以单独复制整个 `scripts/install/wsl-file-manager/` 目录。从仓库根目录执行以下命令即可安装并验证 Explorer 是否选中当前文件。

```bash
/usr/bin/python3 scripts/install/wsl-file-manager/install.py
dbus-send --session --print-reply --dest=org.freedesktop.FileManager1 \
  /org/freedesktop/FileManager1 org.freedesktop.FileManager1.ShowItems \
  "array:string:$(/usr/bin/python3 -c 'from pathlib import Path; print(Path("AGENTS.md").resolve().as_uri())')" string:
```

需要可用的用户 D-Bus 会话、系统 Python 的 `python3-dbus` 和 `python3-gi`、`wslpath` 及 `/mnt/c/Windows/explorer.exe`。系统依赖需预先具备。通过 Windows 默认应用打开文件和网页还需要 Windows PowerShell。

安装脚本保留系统的 `xdg-open`，通过 MIME 关联选择默认应用。没有 DISPLAY 或 WSLg 时，系统的 `xdg-open` 可能跳过 MIME 分发，可直接运行 `~/.local/bin/wslview .` 打开当前目录。FileManager1 定位文件不依赖 DISPLAY。

脚本在用户应用目录注册 `wslview.desktop`，将 `${XDG_CONFIG_HOME:-$HOME/.config}/mimeapps.list` 中的目录、HTTP、HTTPS、HTML 和 XHTML 默认关联设为该应用，保留其他关联。已有 MIME 配置在修改前自动备份。可用以下命令验证。

```bash
command -v xdg-open
xdg-mime query default inode/directory
xdg-mime query default x-scheme-handler/https
xdg-open .
```

脚本将 `wslview` 和 `wsl-file-manager` 安装到当前用户的 `~/.local/bin`，在 `${XDG_DATA_HOME:-$HOME/.local/share}/dbus-1/services` 生成包含当前用户绝对路径的服务文件。D-Bus 按需启动服务，空闲 60 秒后退出。重复安装会跳过相同文件。除 MIME 配置外，遇到内容不同的文件时默认停止，核对后可追加 `--force` 备份为同目录的 `.bak` 再替换。已有备份不会被覆盖。

### 仓库验证

```bash
python3 .cache/remote-dev/remote-dev.py test -p codex-tui --lib \
  -E 'test(app::sidebar_document) | test(sidebar_file) | test(local_settings::tests)'
git diff --check
```
