use super::NativeTransport;
use super::NotificationHost;
use codex_terminal_detection::TerminalName;
use pretty_assertions::assert_eq;

#[test]
fn windows_and_wsl_integrated_terminals_use_windows_toasts() {
    for host in [NotificationHost::Windows, NotificationHost::Wsl] {
        for terminal in [TerminalName::VsCode, TerminalName::WindowsTerminal] {
            assert_eq!(
                NativeTransport::for_terminal(host, terminal, /*windows_terminal_session*/ false),
                Some(NativeTransport::WindowsToast)
            );
        }
        assert_eq!(
            NativeTransport::for_terminal(
                host,
                TerminalName::Unknown,
                /*windows_terminal_session*/ true,
            ),
            Some(NativeTransport::WindowsToast)
        );
    }
}

#[test]
fn vscode_uses_the_local_desktop_transport() {
    for (host, expected) in [
        (
            NotificationHost::MacOs,
            Some(NativeTransport::MacOsNotification),
        ),
        (
            NotificationHost::LinuxDesktop,
            Some(NativeTransport::LinuxNotification),
        ),
        (NotificationHost::Other, None),
    ] {
        assert_eq!(
            NativeTransport::for_terminal(
                host,
                TerminalName::VsCode,
                /*windows_terminal_session*/ false,
            ),
            expected
        );
    }
}

#[test]
fn windows_terminal_marker_does_not_override_a_known_terminal_or_non_windows_host() {
    for (host, terminal) in [
        (NotificationHost::Wsl, TerminalName::WezTerm),
        (NotificationHost::Windows, TerminalName::Ghostty),
        (NotificationHost::LinuxDesktop, TerminalName::Unknown),
        (NotificationHost::LinuxDesktop, TerminalName::WindowsTerminal),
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
