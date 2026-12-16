# 终端链接

范围：本 fork 的 TUI 链接点击。核对日期：2026-12-04；工作区版本：`0.174.0`。这些约定描述源码行为，已安装的 CLI 需要包含相应修改。

## 普通点击

在 Codex 对话区域中，普通单击链接会由 Codex 在鼠标松开时打开；无需按 Ctrl。拖动产生选区时不会打开链接。该行为适用于交互式对话视图；终端自身的历史滚动区域由终端管理。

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
  -E 'test(app::link_hover) | test(transcript_view::input_tests)'
git diff --check
```

## 在编辑器中打开 sidebar 文件

文件已经显示在 sidebar 后，将焦点切到文件预览，按 `o` 使用 `file_opener` 打开对应文件。操作可用时，预览底部在 `p show path` 后显示 `o open`；窄面板沿用底部提示的自动换行和省略规则。此快捷键不接管搜索、选区、路径展示或链接选择中的输入，也不覆盖已配置的阅读快捷键。工作区 diff 不是单个文件，不提供此操作。

- `vscode`（默认）：执行 `code --reuse-window <来源会话工作目录> --goto <文件[:行[:列]]>`。
- `vscode-insiders`：使用 `code-insiders`，参数相同。
- `cursor`、`windsurf`：分别调用 `cursor`、`windsurf`，与 VS Code 使用相同参数，同时传递来源会话工作目录、文件和起始行列。
- `none`：禁用编辑器打开；按 `o` 会提示已禁用。

各编辑器接收的目录来自打开该文件的来源会话，不使用文件父目录或 TUI 启动目录代替。参数独立传递，支持包含空格和 shell 特殊字符的路径。命令在 TUI 所在环境执行；WSL 使用该环境 PATH 中对应的编辑器命令。调用需要对应命令可用，启动失败会显示错误。支持内嵌 app-server 和本机 daemon。远端 app-server / Cloud 文件没有到本地编辑器的路径映射，暂不支持此操作。

实现依据：[`sidebar_document.rs`](../../../codex-rs/tui/src/app/sidebar_document.rs) 处理焦点与交互模式，[文件操作](../../../codex-rs/tui/src/app/sidebar_document/file_actions.rs) 处理编辑和定位快捷键；[`opener.rs`](../../../codex-rs/tui/src/app/sidebar_document/opener.rs) 构造编辑器命令及参数；[`local_settings.rs`](../../../codex-rs/tui/src/local_settings.rs) 读取并重载客户端 `file_opener`。自动测试核对四种编辑器的参数与路径传递、禁用配置、配置重载和快捷键归属；真实桌面启动仍需交互验证。

## 在文件管理器中定位 sidebar 文件

在本地单文件预览中按 `f`，可在文件管理器中选中当前文件。WSL 和 Windows 显示 `f show in Explorer`，macOS 显示 `f show in Finder`，其他平台显示 `f show in folder`。此操作沿用 `o` 的焦点和快捷键冲突规则，设置 `file_opener = "none"` 后仍可使用。

WSL 下，[文件打开逻辑](../../../codex-rs/tui/src/app/sidebar_document/opener.rs) 先用 `wslpath -w` 转换路径，再调用 Windows 的 `explorer.exe /select,`，需要启用 WSL 互操作。原生 Windows 直接使用 Explorer，macOS 使用 Finder。其他 Linux 桌面优先调用 FileManager1 的 ShowItems，不支持时用 `xdg-open` 打开父目录。

该操作对应 2026-12-14 的工作区版本 `0.177.4`。自动测试覆盖快捷键与预览提示，桌面选中效果需要交互验证。

验证命令：

```bash
python3 .cache/remote-dev/remote-dev.py test -p codex-tui --lib \
  -E 'test(app::sidebar_document) | test(local_settings::tests)'
git diff --check
```
