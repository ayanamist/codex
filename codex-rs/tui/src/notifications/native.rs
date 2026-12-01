//! Desktop notifications for local integrated terminals.

use std::io;
use std::process::Command;
use std::process::Stdio;
use std::sync::mpsc;
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use codex_terminal_detection::TerminalName;
use tokio::io::AsyncWriteExt;

const NOTIFICATION_TIMEOUT: Duration = Duration::from_secs(/*secs*/ 5);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum NotificationHost {
    Windows,
    Wsl,
    MacOs,
    LinuxDesktop,
    Other,
}

impl NotificationHost {
    fn detect() -> Self {
        if cfg!(windows) {
            Self::Windows
        } else if cfg!(target_os = "macos") {
            Self::MacOs
        } else if cfg!(target_os = "linux") && codex_utils_path::is_wsl() {
            Self::Wsl
        } else if cfg!(target_os = "linux")
            && ["DBUS_SESSION_BUS_ADDRESS", "DISPLAY", "WAYLAND_DISPLAY"]
                .into_iter()
                .any(has_env)
        {
            Self::LinuxDesktop
        } else {
            Self::Other
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum NativeTransport {
    WindowsToast,
    MacOsNotification,
    LinuxNotification,
}

impl NativeTransport {
    fn for_terminal(
        host: NotificationHost,
        terminal: TerminalName,
        windows_terminal_session: bool,
    ) -> Option<Self> {
        match (host, terminal) {
            (
                NotificationHost::Windows | NotificationHost::Wsl,
                TerminalName::VsCode | TerminalName::WindowsTerminal,
            ) => Some(Self::WindowsToast),
            (NotificationHost::Windows | NotificationHost::Wsl, TerminalName::Unknown)
                if windows_terminal_session =>
            {
                Some(Self::WindowsToast)
            }
            (NotificationHost::MacOs, TerminalName::VsCode) => Some(Self::MacOsNotification),
            (NotificationHost::LinuxDesktop, TerminalName::VsCode) => Some(Self::LinuxNotification),
            _ => None,
        }
    }

    async fn send(self, message: &str) -> io::Result<()> {
        // NUL and other control characters aren't valid desktop notification text.
        let message: String = message
            .chars()
            .filter(|&ch| !ch.is_control() || matches!(ch, '\t' | '\n' | '\r'))
            .collect();
        match self {
            Self::WindowsToast => windows_toast(&message).await,
            Self::MacOsNotification => macos_notification(&message).await,
            Self::LinuxNotification => linux_notification(&message).await,
        }
    }
}

#[derive(Debug)]
pub struct NativeBackend {
    transport: NativeTransport,
    worker: Option<mpsc::SyncSender<String>>,
}

impl NativeBackend {
    pub(super) fn detect(terminal: TerminalName) -> Option<Self> {
        if crate::clipboard_copy::is_ssh_session() {
            return None;
        }
        let host = NotificationHost::detect();
        let windows_terminal_session = has_env("WT_SESSION") || has_env("WT_PROFILE_ID");
        let transport = NativeTransport::for_terminal(host, terminal, windows_terminal_session)
            .or_else(|| {
                // The WSL shell can be missing TERM_PROGRAM even inside VS Code.
                (host == NotificationHost::Wsl
                    && terminal == TerminalName::Unknown
                    && crate::tui::detect_vscode_terminal() == crate::tui::VscodeDetection::VsCode)
                    .then_some(NativeTransport::WindowsToast)
            })?;
        Some(Self {
            transport,
            worker: None,
        })
    }

    pub(super) fn notify(&mut self, message: &str) -> io::Result<bool> {
        if self.worker.is_none() {
            let (sender, receiver) = mpsc::sync_channel(/*bound*/ 4);
            let transport = self.transport;
            // Even launching a Windows executable can block under WSL. Keep all
            // system notification work off the TUI thread and bound pending work.
            std::thread::Builder::new()
                .name("codex-native-notifications".to_string())
                .spawn(move || send_notifications(transport, receiver))?;
            self.worker = Some(sender);
        }
        let sender = self
            .worker
            .as_ref()
            .ok_or_else(|| io::Error::other("notification worker unavailable"))?;
        match sender.try_send(message.to_owned()) {
            Ok(()) => Ok(true),
            Err(mpsc::TrySendError::Full(_)) => {
                tracing::debug!("Native desktop notification queue is full");
                Ok(false)
            }
            Err(mpsc::TrySendError::Disconnected(_)) => Err(io::Error::new(
                io::ErrorKind::BrokenPipe,
                "notification worker exited",
            )),
        }
    }
}

fn has_env(name: &str) -> bool {
    std::env::var_os(name).is_some_and(|value| !value.is_empty())
}

fn send_notifications(transport: NativeTransport, receiver: mpsc::Receiver<String>) {
    let runtime = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(error) => {
            tracing::warn!(%error, "Failed to start native notification worker");
            return;
        }
    };
    for message in receiver {
        let result = runtime.block_on(async {
            tokio::time::timeout(NOTIFICATION_TIMEOUT, transport.send(&message)).await?
        });
        if let Err(error) = result {
            tracing::warn!(?transport, %error, "Failed to emit native desktop notification");
        }
    }
}

const WINDOWS_TOAST_SCRIPT: &str = r#"
$ErrorActionPreference = 'Stop'
[Console]::InputEncoding = [System.Text.Encoding]::UTF8
$message = [Console]::In.ReadToEnd()
[Windows.UI.Notifications.ToastNotificationManager, Windows.UI.Notifications, ContentType = WindowsRuntime] | Out-Null
[Windows.UI.Notifications.ToastNotification, Windows.UI.Notifications, ContentType = WindowsRuntime] | Out-Null
$xml = [Windows.UI.Notifications.ToastNotificationManager]::GetTemplateContent(
    [Windows.UI.Notifications.ToastTemplateType]::ToastText02)
$text = $xml.GetElementsByTagName('text')
$text.Item(0).InnerText = 'Codex'
$text.Item(1).InnerText = $message
$toast = [Windows.UI.Notifications.ToastNotification]::new($xml)
$appId = '{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\WindowsPowerShell\v1.0\powershell.exe'
[Windows.UI.Notifications.ToastNotificationManager]::CreateToastNotifier($appId).Show($toast)
"#;

async fn windows_toast(message: &str) -> io::Result<()> {
    let executable = codex_utils_path::system_executable(if cfg!(windows) {
        "powershell"
    } else {
        "powershell.exe"
    })
    .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "Windows PowerShell is unavailable"))?;
    let encoded_script = STANDARD.encode(
        WINDOWS_TOAST_SCRIPT
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect::<Vec<_>>(),
    );

    #[cfg(windows)]
    let mut command = {
        use std::os::windows::process::CommandExt;
        use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;

        let mut command = Command::new(&executable);
        command.creation_flags(CREATE_NO_WINDOW);
        command
    };
    #[cfg(not(windows))]
    let mut command = {
        // The Linux shell gives WSL interop a killable process even if exec blocks.
        let mut command = Command::new("/bin/sh");
        command
            .args(["-c", "exec \"$@\"", "codex-wsl-notify"])
            .arg(&executable);
        command
    };
    command
        .args(["-NoLogo", "-NoProfile", "-NonInteractive", "-EncodedCommand"])
        .arg(encoded_script);
    if let Some(directory) = executable.parent() {
        command.current_dir(directory);
    }
    run_notifier(command, "Windows PowerShell", Some(message)).await
}

async fn macos_notification(message: &str) -> io::Result<()> {
    let mut command = Command::new("/usr/bin/osascript");
    command
        .args([
            "-e",
            "on run argv",
            "-e",
            "display notification (item 1 of argv) with title \"Codex\"",
            "-e",
            "end run",
            "--",
        ])
        .arg(message);
    run_notifier(command, "osascript", /*input*/ None).await
}

async fn run_notifier(mut command: Command, program: &str, input: Option<&str>) -> io::Result<()> {
    command
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let mut child = tokio::process::Command::from(command)
        .kill_on_drop(true)
        .spawn()?;
    if let Some(input) = input {
        let mut stdin = child
            .stdin
            .take()
            .ok_or_else(|| io::Error::other("notification helper stdin is unavailable"))?;
        stdin.write_all(input.as_bytes()).await?;
    }
    let status = child.wait().await?;
    if status.success() {
        Ok(())
    } else {
        Err(io::Error::other(format!("{program} exited with {status}")))
    }
}

#[cfg(target_os = "linux")]
async fn linux_notification(message: &str) -> io::Result<()> {
    let service = "org.freedesktop.Notifications";
    let connection = zbus::Connection::session().await.map_err(io::Error::other)?;
    let proxy = zbus::Proxy::new(&connection, service, "/org/freedesktop/Notifications", service)
        .await
        .map_err(io::Error::other)?;
    let capabilities: Vec<String> = proxy
        .call("GetCapabilities", &())
        .await
        .map_err(io::Error::other)?;
    let body: std::borrow::Cow<'_, str> = if capabilities
        .iter()
        .any(|capability| capability == "body-markup")
    {
        std::borrow::Cow::Owned(
            message
                .replace('&', "&amp;")
                .replace('<', "&lt;")
                .replace('>', "&gt;"),
        )
    } else {
        std::borrow::Cow::Borrowed(message)
    };
    let actions: &[&str] = &[];
    let hints = std::collections::HashMap::<&str, zbus::zvariant::Value<'_>>::new();
    let _: u32 = proxy
        .call(
            "Notify",
            &(
                "Codex",
                0_u32,
                "",
                "Codex",
                body.as_ref(),
                actions,
                hints,
                -1_i32,
            ),
        )
        .await
        .map_err(io::Error::other)?;
    Ok(())
}

#[cfg(not(target_os = "linux"))]
async fn linux_notification(_message: &str) -> io::Result<()> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "D-Bus notifications require Linux",
    ))
}

#[cfg(test)]
#[path = "native_tests.rs"]
mod tests;
