//! Open a preview using client preferences and the source conversation's workspace.

use crate::markdown_render::SourceLocation;
use codex_config::types::UriBasedFileOpener;
use codex_utils_path_uri::PathUri;
use color_eyre::eyre::Result;
use color_eyre::eyre::eyre;
use std::process::Stdio;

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

async fn explorer_path(path: &std::path::Path) -> Result<std::ffi::OsString> {
    if cfg!(windows) {
        return Ok(path.as_os_str().to_owned());
    }
    let output = tokio::process::Command::new("wslpath")
        .arg("-w")
        .arg(path)
        .output()
        .await?;
    if !output.status.success() {
        return Err(eyre!(
            "wslpath failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    let windows = std::str::from_utf8(&output.stdout)?.trim_end_matches(['\r', '\n']);
    if windows.is_empty() {
        return Err(eyre!("wslpath returned an empty path"));
    }
    Ok(windows.into())
}

fn uses_explorer() -> bool {
    // Footer rendering must not read /proc/version on every frame.
    static WSL: std::sync::LazyLock<bool> = std::sync::LazyLock::new(codex_utils_path::is_wsl);
    cfg!(windows) || *WSL
}

pub(super) fn reveal_label() -> &'static str {
    // Keep footer wrapping stable across snapshot hosts.
    if cfg!(test) {
        "show in folder"
    } else if uses_explorer() {
        "show in Explorer"
    } else if cfg!(target_os = "macos") {
        "show in Finder"
    } else {
        "show in folder"
    }
}

pub(super) async fn reveal(path: &PathUri) -> Result<()> {
    let file = path.to_abs_path()?;
    let file = file.as_path();
    if uses_explorer() {
        let windows = explorer_path(file).await?;
        // Explorer can return a nonzero status even when it selects the file.
        let mut child = tokio::process::Command::new("explorer.exe")
            .arg("/select,")
            .arg(windows)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        tokio::spawn(async move {
            let _ = child.wait().await;
        });
        return Ok(());
    }
    let mut command = if cfg!(target_os = "macos") {
        let mut command = tokio::process::Command::new("open");
        command.arg("-R").arg(file);
        command
    } else {
        let uri = url::Url::from_file_path(file).map_err(|_| eyre!("Invalid file path"))?;
        if tokio::process::Command::new("dbus-send")
            .args([
                "--session",
                "--print-reply",
                "--dest=org.freedesktop.FileManager1",
                "/org/freedesktop/FileManager1",
                "org.freedesktop.FileManager1.ShowItems",
            ])
            .arg(format!("array:string:{}", uri.as_str().replace(',', "%2C")))
            .arg("string:")
            .output()
            .await
            .is_ok_and(|output| output.status.success())
        {
            return Ok(());
        }
        let mut command = tokio::process::Command::new("xdg-open");
        command.arg(
            file.parent()
                .ok_or_else(|| eyre!("Missing parent directory"))?,
        );
        command
    };
    let output = command.output().await?;
    if !output.status.success() {
        return Err(eyre!(
            "File manager exited with {}: {}",
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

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
