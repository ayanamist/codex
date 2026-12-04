use super::NativeTransport;
use super::NotificationHost;
use codex_terminal_detection::TerminalName;
use pretty_assertions::assert_eq;

#[test]
fn windows_terminal_uses_windows_toasts_on_windows_and_wsl() {
    for host in [NotificationHost::Windows, NotificationHost::Wsl] {
        for (terminal, windows_terminal_session) in [
            (TerminalName::WindowsTerminal, false),
            (TerminalName::Unknown, true),
        ] {
            assert_eq!(
                NativeTransport::for_terminal(host, terminal, windows_terminal_session),
                Some(NativeTransport::WindowsToast)
            );
        }
    }
}

#[test]
fn vscode_never_uses_native_notifications() {
    for host in [
        NotificationHost::Windows,
        NotificationHost::Wsl,
        NotificationHost::Other,
    ] {
        for windows_terminal_session in [false, true] {
            assert_eq!(
                NativeTransport::for_terminal(host, TerminalName::VsCode, windows_terminal_session),
                None
            );
        }
    }
}

#[test]
fn windows_terminal_marker_does_not_override_a_known_terminal_or_non_windows_host() {
    for (host, terminal) in [
        (NotificationHost::Wsl, TerminalName::WezTerm),
        (NotificationHost::Windows, TerminalName::Ghostty),
        (NotificationHost::Other, TerminalName::Unknown),
        (NotificationHost::Other, TerminalName::WindowsTerminal),
    ] {
        assert_eq!(
            NativeTransport::for_terminal(host, terminal, /*windows_terminal_session*/ true),
            None
        );
    }

    assert_eq!(
        NativeTransport::for_terminal(
            NotificationHost::Wsl,
            TerminalName::Unknown,
            /*windows_terminal_session*/ false,
        ),
        None
    );
}
