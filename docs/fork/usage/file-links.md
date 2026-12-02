# 对话文件链接

适用范围为本 fork 的 Codex CLI TUI。2026-12-02 根据工作区版本 `0.172.0` 的实现整理。

对话中的 Markdown 文件引用会显示绝对路径和已有的行列号。相对路径以该条消息所属工作目录为基准。缺少工作目录时保留原路径。内置文档查看器可用时，点击链接仍会打开内置查看器。

如果希望交给宿主编辑器，在 `~/.codex/config.toml` 的 `[features]` 段设置 `tui_workspace = false`。这也会关闭工作区侧栏。也可以临时覆盖这项配置。

```bash
codex -c 'features.tui_workspace=false'
```

本地工作区默认根据 `TERM_PROGRAM` 识别编辑器。支持的值为 `vscode`、`vscode-insiders`、`cursor`、`windsurf` 和 `zed`。可在集成终端运行 `printenv TERM_PROGRAM` 核对实际值。显式配置 `file_opener` 会覆盖自动检测。设置 `file_opener = "none"` 可关闭 Codex 生成的编辑器 URI，路径仍可复制或交给终端自己的路径识别。

在 `TERM_PROGRAM=zed` 且文件打开器选择 Zed 时，本地文件链接向终端输出 `file:///绝对路径:行:列`（没有行列号时省略后缀），路径中的空格、`#` 和中文按 URI 编码。Zed 终端可将它作为工作区文件路径导航。其他编辑器仍输出各自的编辑器 URI；在其他终端显式选择 `file_opener = "zed"` 时也保留 `zed://file/`，供系统交给 Zed。

Codex 处理的 Zed 文件链接点击会调用 PATH 中的 `zed` 命令，传入解码后的绝对路径及已有的行列号。WSL 中应使用 Zed 提供的 WSL 启动脚本，由它转发发行版和用户信息；不经过 `xdg-open` 或浏览器，也不依赖系统注册 `zed://` 处理器。找不到 `zed` 或启动失败时，对话中会显示打开错误。

终端链接和 Codex 点击动作分别生成：文件引用在 Zed 终端中使用 `file://`，Codex 内部保留编辑器打开动作，避免将文件引用交给浏览器。生成的 HTML 预览等受信任产物仍使用原有文件打开方式。其他编辑器 URI 仍由系统交给对应编辑器，目标窗口由编辑器选择。由终端接管的 Ctrl+点击或滚动历史链接遵循终端自身的文件和 URI 处理规则。

如果终端中间层改写了 `TERM_PROGRAM`，且 Codex 无法识别编辑器，就只显示路径。远端工作区和 SSH 终端保留路径和可用的内置预览，避免把远端路径交给本机编辑器。

[配置定义](../../../codex-rs/config/src/types.rs) · [链接处理](../../../codex-rs/tui/src/terminal_hyperlinks.rs) · [点击处理](../../../codex-rs/tui/src/app/history_ui.rs) · [Zed CLI 文档](https://zed.dev/docs/reference/cli) · [Zed URI 参考提交](https://github.com/rbright/codex/commit/15e2cee08c95bd4a5343e177480924817f4d1814)

## 验证

2026-12-02 在 Linux 远端构建环境验证：438 项定向测试全部通过，覆盖流式与完成态渲染、绝对路径复制、内置预览、语音转录文件链接、转录浮层、编辑器选择和 URI 编码。回归测试确认：旧代码向 Zed 终端输出 `zed://file/`，改为 `file://` 后通过；Codex 直接点击仍进入 Zed 打开动作，HTML 预览等产物保留原处理方式。测试还覆盖 Zed 终端及打开器的组合、空格、`#`、中文文件名、行列号和线程跳转。修改文件的 `rustfmt --check` 通过。本机 WSL 的实际启动验证中，使用 Zed 自带脚本打开仓库内的 `history_ui.rs:468:1`，命令退出码为 0；只读检查 Windows Zed 的状态数据库确认对应文件已成为活动编辑器项。

随后构建包含本次修改的 Linux x86_64 CLI，在本机通过 `--version`、`--help`、动态库依赖及文件哈希检查。用户替换测试二进制后确认：在 Zed 的 WSL 终端点击本地文件链接，打开行为符合预期。证据为当前源码、远端测试和构建输出、本机启动及编辑器状态，以及用户的实际点击验证；桌面光标的行列位置未单独确认。

```bash
python3 .cache/remote-dev/remote-dev.py test --offline -p codex-tui --lib \
  -E 'test(history_ui) | test(markdown) | test(terminal_hyperlinks) | test(file_link) | test(document_link) | test(file_citation) | test(spoken_artifacts) | test(pager_overlay) | test(thread_links)'
python3 .cache/remote-dev/remote-dev.py exec -- rustfmt --edition 2024 --check \
  codex-rs/tui/src/terminal_hyperlinks.rs codex-rs/tui/src/terminal_hyperlinks_tests.rs \
  codex-rs/tui/src/app/history_ui.rs codex-rs/tui/src/app/history_ui_tests.rs
```
