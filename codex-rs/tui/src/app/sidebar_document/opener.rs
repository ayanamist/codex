//! Open a preview using client preferences and the source conversation's workspace.

use super::App;
use super::AppServerSession;
use super::FileLink;
use crate::app_event::AppEvent;
use crate::app_server_session::fs::resolve_preview_path;
use crate::markdown_render::SourceLocation;
use crate::sidebar_file::LocalFile;
use crate::sidebar_file::Viewer;
use crate::tui::Tui;
use crate::tui::TuiEvent;
use codex_app_server_client::AppServerPath;
use codex_config::types::UriBasedFileOpener;
use codex_protocol::ThreadId;
use codex_utils_path_uri::PathUri;
use color_eyre::eyre::Result;
use color_eyre::eyre::eyre;
use crossterm::event::KeyModifiers;
use crossterm::event::MouseButton;
use crossterm::event::MouseEventKind;
use std::process::Stdio;

fn editor_click(event: &TuiEvent) -> bool {
    matches!(event, TuiEvent::Mouse(mouse)
        if mouse.modifiers == KeyModifiers::CONTROL
            && mouse.kind == MouseEventKind::Down(MouseButton::Left))
}

impl App {
    // Only consume an explicit editor gesture. All other activations keep
    // the normal sidebar event and its focus and backend checks.
    pub(in crate::app) fn try_edit_transcript_link(
        &mut self,
        tui: &Tui,
        server: &AppServerSession,
        source: ThreadId,
        link: &FileLink,
        event: &TuiEvent,
    ) -> bool {
        if !editor_click(event)
            || !crate::terminal_hyperlinks::handles_editor_clicks()
            || self.local_settings.file_opener == UriBasedFileOpener::None
            || self.reconnect.offline
            || self.app_server_target.uses_remote_workspace()
            || self.thread_backend_id(source) != Some(server.backend_id())
            || !crate::projectless::has_only_local_environments(&self.environment_manager)
            || !server.can_use_local_desktop()
            || !self.document_preview_available(tui, server)
        {
            return false;
        }
        let link = link.clone();
        let Ok(permit) = tui.desktop_worker.clone().try_acquire_owned() else {
            self.chat_widget
                .add_error_message("Desktop busy. Try again.".into());
            return true;
        };
        let reader = server.request_view();
        let opener = self.local_settings.file_opener;
        let tx = self.app_event_tx.clone();
        tokio::spawn(async move {
            let _permit = permit;
            let edit = open_link(&reader, source, link, opener);
            let result = tokio::time::timeout(std::time::Duration::from_secs(10), edit).await;
            let message = match result {
                Ok(Ok(())) => return,
                Ok(Err(err)) => format!("Could not open editor: {err}"),
                Err(_) => "Editor timed out".into(),
            };
            tx.send(AppEvent::InsertHistoryCell(Box::new(
                crate::history_cell::new_error_event(message),
            )));
        });
        true
    }
}

// Without a tab there is no preview identity to reuse. Check the source
// workspace and the text file before handing its path to the editor.
async fn open_link(
    reader: &AppServerSession,
    source: ThreadId,
    link: FileLink,
    opener: UriBasedFileOpener,
) -> Result<()> {
    let fs = reader.file_system();
    let cwd = fs.preview_workspace(source).await?;
    let original = AppServerPath::from_app_server(link.path);
    let path = resolve_preview_path(&original, &cwd)?;
    let file = LocalFile::inspect(&path)
        .await
        .filter(|file| file.viewer == Some(Viewer::Default))
        .ok_or_else(|| eyre!("Expected an editable local file"))?;
    #[cfg(windows)]
    let bytes = {
        let (_tx, rx) = tokio::sync::watch::channel(());
        crate::app_server_session::fs::windows_preview::WindowsPreview::new(rx)
            .read(reader, source, &original, &path, Some(file))
            .await?
    };
    #[cfg(not(windows))]
    let bytes = reader
        .read_model_snapshot(source, &original, &path, &mut None)
        .await?;
    AppServerSession::preview_text(bytes)?;
    if fs.preview_workspace(source).await? != cwd
        || fs.verified_file(source, &original, &path, Some(file)).await != Some(file)
    {
        return Err(eyre!("Workspace or file changed. Try again."));
    }
    open(opener, &path, &cwd, link.location).await
}

#[derive(Debug, PartialEq)]
struct Target {
    program: &'static str,
    args: Vec<String>,
}

fn target(
    opener: UriBasedFileOpener,
    path: &PathUri,
    cwd: &PathUri,
    location: Option<SourceLocation>,
) -> Result<Target> {
    let program = match opener {
        UriBasedFileOpener::VsCode => "code",
        UriBasedFileOpener::VsCodeInsiders => "code-insiders",
        UriBasedFileOpener::Cursor => "cursor",
        UriBasedFileOpener::Windsurf => "windsurf",
        UriBasedFileOpener::None => return Err(eyre!("file_opener is disabled")),
    };
    let suffix = location
        .map(|location| {
            let start = location.start;
            match start.column {
                Some(column) => format!(":{}:{column}", start.line),
                None => format!(":{}", start.line),
            }
        })
        .unwrap_or_default();
    // Keep the workspace as an explicit argument: current_dir alone does not tell the
    // editor which folder to open. Separate arguments preserve spaces and metacharacters.
    let file = path.to_abs_path()?.to_string_lossy().into_owned();
    let cwd = cwd.to_abs_path()?.to_string_lossy().into_owned();
    Ok(Target {
        program,
        args: vec![
            "--reuse-window".into(),
            cwd,
            "--goto".into(),
            format!("{file}{suffix}"),
        ],
    })
}

pub(super) async fn open(
    opener: UriBasedFileOpener,
    path: &PathUri,
    cwd: &PathUri,
    location: Option<SourceLocation>,
) -> Result<()> {
    let Target { program, args } = target(opener, path, cwd, location)?;
    // Resolve .cmd shims on Windows, as the composer external editor does.
    #[cfg(windows)]
    let program = which::which(program)?;
    let output = tokio::process::Command::new(program)
        .args(args)
        .kill_on_drop(true)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .output()
        .await?;
    if !output.status.success() {
        return Err(eyre!(
            "Editor exited with {}: {}",
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    Ok(())
}

pub(super) struct Editor {
    pub(super) opener: UriBasedFileOpener,
    pub(super) cwd: PathUri,
    pub(super) location: Option<SourceLocation>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_ctrl_left_press_requests_the_editor() {
        let click = |kind, modifiers| {
            editor_click(&TuiEvent::Mouse(crossterm::event::MouseEvent {
                kind,
                modifiers,
                column: 0,
                row: 0,
            }))
        };
        let down = MouseEventKind::Down(MouseButton::Left);
        let up = MouseEventKind::Up(MouseButton::Left);
        assert!(click(down, KeyModifiers::CONTROL));
        assert!(!click(up, KeyModifiers::CONTROL));
        assert!(!click(down, KeyModifiers::NONE));
        assert!(!click(up, KeyModifiers::NONE));
        assert!(!click(down, KeyModifiers::CONTROL | KeyModifiers::SHIFT));
        assert!(!click(
            MouseEventKind::Down(MouseButton::Right),
            KeyModifiers::CONTROL
        ));
    }

    #[test]
    fn editors_receive_workspace_and_file_location_as_separate_arguments() -> Result<()> {
        let cwd = PathUri::from_host_native_path(std::env::current_dir()?)?;
        let path = cwd.join("docs/a b#$().rs")?;
        for (opener, program) in [
            (UriBasedFileOpener::VsCode, "code"),
            (UriBasedFileOpener::VsCodeInsiders, "code-insiders"),
            (UriBasedFileOpener::Cursor, "cursor"),
            (UriBasedFileOpener::Windsurf, "windsurf"),
        ] {
            assert_eq!(
                target(
                    opener,
                    &path,
                    &cwd,
                    Some(SourceLocation::single(12, Some(3)))
                )?,
                Target {
                    program,
                    args: vec![
                        "--reuse-window".into(),
                        cwd.to_abs_path()?.to_string_lossy().into_owned(),
                        "--goto".into(),
                        format!("{}:12:3", path.to_abs_path()?.display())
                    ],
                }
            );
        }
        Ok(())
    }

    #[test]
    fn none_is_disabled() -> Result<()> {
        let cwd = PathUri::from_host_native_path(std::env::current_dir()?)?;
        let path = cwd.join("file.rs")?;
        assert!(target(UriBasedFileOpener::None, &path, &cwd, None).is_err());
        Ok(())
    }
}
