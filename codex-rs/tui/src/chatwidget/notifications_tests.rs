use super::Notification;
use pretty_assertions::assert_eq;

#[test]
fn completion_notification_renders_markdown_as_plain_text() {
    for (response, expected) in [
        (
            "## 已完成\n\n已修复 **通知显示**，修改了 `native.rs`，详见 [说明](https://example.com)。",
            "已完成 已修复 通知显示，修改了 native.rs，详见 说明。",
        ),
        (
            "> 引用\n\n- 第一项\n- ~~旧内容~~ *新内容*\n\n```sh\necho a_b '*'\n```",
            "引用 第一项 旧内容 新内容 echo a_b '*'",
        ),
        (
            "| 文件 | 状态 |\n| --- | --- |\n| `a_b.rs` | **完成** |",
            "文件 状态 a_b.rs 完成",
        ),
        (
            "- [x] 完成\n- [ ] 待办\n\n![结果图](https://example.com/image.png)",
            "完成 待办 结果图",
        ),
        (
            "a**加粗**b &amp; <https://example.com>",
            "a加粗b & https://example.com",
        ),
        ("已完成\n\n  下一步\t继续", "已完成 下一步 继续"),
        ("---\n\n***", "Agent turn complete"),
        (" \n\t", "Agent turn complete"),
    ] {
        assert_eq!(
            Notification::AgentTurnComplete {
                response: response.to_string(),
            }
            .display(),
            expected,
            "response: {response:?}"
        );
    }
}

#[test]
fn completion_notification_parses_links_before_truncation() {
    let label = "好".repeat(210);
    let response = format!("[**{label}**](https://example.com/long-destination)");
    assert_eq!(
        Notification::agent_turn_preview(&response),
        Notification::agent_turn_preview(&label)
    );
}

#[test]
fn approval_notification_keeps_literal_command() {
    assert_eq!(
        Notification::ExecApprovalRequested {
            subject: "echo **/*.rs a_b `pwd`".to_string(),
        }
        .display(),
        "Approval requested: echo **/*.rs a_b `pwd`"
    );
}
