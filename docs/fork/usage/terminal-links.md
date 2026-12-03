# 终端链接

范围：本 fork 的 TUI 链接点击。核对日期：2026-12-03；工作区版本：`0.173.0`。这些约定描述源码行为，已安装的 CLI 需要包含相应修改。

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
